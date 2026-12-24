//! `osm-faucet` — the registrar top-up service for the OpenStreetMap
//! registry app.
//!
//! A fresh registrar account cannot pay its first registration fee. This
//! service holds a **dedicated faucet wallet** (funded by bridging from
//! the operator's mining wallet; its keys live only on the service host,
//! never in the app package) and pays one fixed claim per account per
//! period to accounts below the balance threshold. The rules live in
//! [`logos_osm::faucet`]; this binary is the HTTP + wallet plumbing:
//!
//! - `GET /health` — `{ ok, faucet_account, balance, amount, period_secs }`
//! - `POST /claim` `{ account, initial_key? }` — pays the claim, or
//!   refuses with one plain sentence. `initial_key` is needed only for
//!   an account that has never received funds (it names the account to
//!   the native-token program); the app passes it when Wallez exposes it.
//!
//! Rate limiting is layered: one claim per account per period and a
//! global per-period cap (the ledger, persisted across restarts), plus
//! one claim per client IP per period in memory. Claims are serialized
//! through one mutex so concurrent requests cannot race the wallet nonce.
//!
//! Configuration is environment-only (see `docs/faucet.md`):
//! `FAUCET_WALLET_DIR`, `FAUCET_ACCOUNT`, `FAUCET_PASSWORD_FILE`,
//! `FAUCET_BIND`, `FAUCET_SEQUENCER`, `FAUCET_LEDGER`, and rule overrides
//! `FAUCET_AMOUNT`, `FAUCET_PERIOD_SECS`, `FAUCET_MAX_PER_PERIOD`.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use lee_core::account::AccountId;
use lee_core::signing_key::SigningKeyState;
use logos_osm::faucet::{ClaimLedger, FaucetRules};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wallet::config::{SequencerConnectionData, WalletConfigOverrides};
use wallet::program_facades::{native_token_transfer::NativeTokenTransfer, CreditDelivery};
use wallet::{AccountIdentity, WalletCore};

#[derive(Clone)]
struct Config {
    wallet_dir: PathBuf,
    account: AccountId,
    password: String,
    bind: String,
    sequencer: String,
    ledger_path: PathBuf,
    rules: FaucetRules,
}

impl Config {
    fn from_env() -> Result<Self> {
        let wallet_dir = PathBuf::from(
            std::env::var("FAUCET_WALLET_DIR")
                .context("FAUCET_WALLET_DIR must name the faucet wallet directory")?,
        );
        let account_raw = std::env::var("FAUCET_ACCOUNT")
            .context("FAUCET_ACCOUNT must name the faucet public account (base58)")?;
        let account = parse_account(&account_raw).context("FAUCET_ACCOUNT")?;
        // Password from a mode-600 file, never from the app or the repo.
        // The env fallback exists for systemd EnvironmentFile setups.
        let password = match std::env::var("FAUCET_PASSWORD_FILE") {
            Ok(path) => std::fs::read_to_string(&path)
                .with_context(|| format!("reading FAUCET_PASSWORD_FILE {path}"))?
                .trim_end_matches(['\n', '\r'])
                .to_string(),
            Err(_) => std::env::var("FAUCET_WALLET_PASSWORD").unwrap_or_default(),
        };
        let mut rules = FaucetRules::default();
        if let Ok(v) = std::env::var("FAUCET_AMOUNT") {
            rules.amount = v.parse().context("FAUCET_AMOUNT")?;
            rules.balance_threshold = rules.amount;
            rules.reserve = rules.amount;
        }
        if let Ok(v) = std::env::var("FAUCET_PERIOD_SECS") {
            rules.period_secs = v.parse().context("FAUCET_PERIOD_SECS")?;
        }
        if let Ok(v) = std::env::var("FAUCET_MAX_PER_PERIOD") {
            rules.max_claims_per_period = v.parse().context("FAUCET_MAX_PER_PERIOD")?;
        }
        Ok(Self {
            ledger_path: std::env::var("FAUCET_LEDGER")
                .map(PathBuf::from)
                .unwrap_or_else(|_| wallet_dir.join("faucet-ledger.json")),
            wallet_dir,
            account,
            password,
            bind: std::env::var("FAUCET_BIND").unwrap_or_else(|_| "127.0.0.1:8787".to_string()),
            sequencer: std::env::var("FAUCET_SEQUENCER")
                .unwrap_or_else(|_| "https://testnet.lez.logos.co".to_string()),
            rules,
        })
    }
}

/// Accept the base58 form wallets display, the `Public/<base58>` form,
/// or 64-char hex — the same shapes the app accepts for a registrar.
fn parse_account(raw: &str) -> Result<AccountId> {
    let s = raw.trim().strip_prefix("Public/").unwrap_or(raw.trim());
    if s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        let bytes = hex::decode(s).context("account hex")?;
        let arr: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("account id must be 32 bytes"))?;
        return Ok(AccountId::new(arr));
    }
    AccountId::from_str(s).map_err(|e| anyhow::anyhow!("account id must be base58 or hex: {e}"))
}

/// Persisted service state: the claim ledger plus per-IP last claims.
#[derive(Default, Serialize, Deserialize)]
struct ServiceState {
    ledger: ClaimLedger,
    #[serde(default)]
    ip_last_claim: HashMap<String, u64>,
}

struct Service {
    config: Config,
    state: Mutex<ServiceState>,
    /// Serializes transfers: one wallet, one nonce sequence.
    claim_lock: tokio::sync::Mutex<()>,
}

impl Service {
    fn load_state(&self) -> ServiceState {
        std::fs::read(&self.config.ledger_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save_state(&self, state: &ServiceState) -> Result<()> {
        let tmp = self.config.ledger_path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(state)?)?;
        std::fs::rename(&tmp, &self.config.ledger_path)?;
        Ok(())
    }

    fn open_wallet(&self) -> Result<WalletCore<sequencer_service_rpc::SequencerClient>> {
        // Both wallet layouts in the wild: the LEZ CLI writes
        // wallet_config.json + storage.json; the app's embedded wallet
        // writes config.json + storage.
        let (config_path, storage_path) =
            if self.config.wallet_dir.join("wallet_config.json").exists() {
                (
                    self.config.wallet_dir.join("wallet_config.json"),
                    self.config.wallet_dir.join("storage.json"),
                )
            } else {
                (
                    self.config.wallet_dir.join("config.json"),
                    self.config.wallet_dir.join("storage"),
                )
            };
        anyhow::ensure!(
            config_path.exists(),
            "no faucet wallet at {}",
            self.config.wallet_dir.display()
        );
        let overrides = WalletConfigOverrides {
            sequencer: Some(SequencerConnectionData {
                sequencer_addr: self
                    .config
                    .sequencer
                    .parse()
                    .context("FAUCET_SEQUENCER is not a usable URL")?,
                basic_auth: None,
            }),
            seq_tx_poll_max_blocks: Some(200),
            seq_poll_max_retries: Some(2000),
            seq_poll_timeout: Some(Duration::from_secs(3)),
            // Small sync batches: the sequencer caps responses at
            // 10 MiB and a 40-block batch already exceeds it, which
            // wedged claim sync with "Response is too big".
            seq_block_poll_max_amount: Some(5),
            ..Default::default()
        };
        WalletCore::new_update_chain(
            config_path,
            storage_path,
            Some(overrides),
            &self.config.password,
        )
        .context("opening faucet wallet")
    }

    async fn balance(&self, account: AccountId) -> Result<u128> {
        let wallet = self.open_wallet()?;
        // A brand-new account may not exist on chain yet; that is a
        // zero balance for claim purposes, not an error.
        Ok(wallet.get_account_balance(account).await.unwrap_or(0))
    }

    async fn health(&self) -> Value {
        let balance = self.balance(self.config.account).await.ok();
        json!({
            "ok": balance.is_some(),
            "faucet_account": self.config.account.to_string(),
            "balance": balance.map(|b| b.to_string()),
            "amount": self.config.rules.amount.to_string(),
            "period_secs": self.config.rules.period_secs,
            "message": match balance {
                Some(b) if b >= self.config.rules.amount + self.config.rules.reserve =>
                    "The faucet can pay claims.".to_string(),
                Some(_) => "The faucet is low on funds right now.".to_string(),
                None => "The faucet could not read its balance.".to_string(),
            },
        })
    }

    /// Pay one claim, or refuse with a plain sentence. The ledger is
    /// recorded only after the transfer is submitted and polled, so a
    /// failed send never burns the account's period.
    async fn claim(
        &self,
        account: AccountId,
        initial_key: Option<SigningKeyState>,
        client_ip: &str,
    ) -> std::result::Result<Value, String> {
        let _guard = self.claim_lock.lock().await;
        let now = now_unix();
        let rules = &self.config.rules;
        {
            let state = self.state.lock().unwrap();
            if let Some(&last) = state.ip_last_claim.get(client_ip) {
                if now.saturating_sub(last) < rules.period_secs {
                    return Err(
                        "This connection already claimed from the faucet. Try again tomorrow."
                            .to_string(),
                    );
                }
            }
        }
        if account == self.config.account {
            return Err("The faucet cannot claim from itself.".to_string());
        }
        let mut wallet = self.open_wallet().map_err(|e| format!("{e:#}"))?;
        wallet
            .sync_to_latest_block()
            .await
            .map_err(|e| format!("faucet wallet sync failed: {e:#}"))?;
        let account_balance = wallet.get_account_balance(account).await.unwrap_or(0);
        let faucet_balance = wallet
            .get_account_balance(self.config.account)
            .await
            .map_err(|e| format!("reading faucet balance: {e:#}"))?;
        let amount = {
            let state = self.state.lock().unwrap();
            state
                .ledger
                .decide(
                    rules,
                    &account.to_string(),
                    account_balance,
                    faucet_balance,
                    now,
                )
                .map_err(|refusal| refusal.plain())?
        };
        let recipient = match initial_key {
            Some(key) => AccountIdentity::public_foreign(key)
                .ok_or_else(|| "That initial key names no account.".to_string())?,
            None => AccountIdentity::PublicNoSign(account),
        };
        if recipient.account_id() != account {
            return Err("The initial key does not match the account.".to_string());
        }
        let (tx_hash, _) = NativeTokenTransfer(&wallet)
            .transfer(
                AccountIdentity::Public(self.config.account),
                recipient,
                amount,
                CreditDelivery::Automatic,
            )
            .await
            .map_err(|e| {
                format!(
                    "The faucet could not send the claim ({e:?}). If this account has never \
                     received funds, it may need its initial key."
                )
            })?;
        // Poll for inclusion; a submitted tx that is slow to land still
        // counts as paid (recording prevents a double claim), and the
        // reply says so plainly.
        let mut included = false;
        for _ in 0..60 {
            if wallet.poll_transaction(tx_hash).await.is_ok() {
                included = true;
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        {
            let mut state = self.state.lock().unwrap();
            state.ledger.record(rules, &account.to_string(), now);
            state.ip_last_claim.insert(client_ip.to_string(), now);
            let window_start = now.saturating_sub(rules.period_secs);
            state.ip_last_claim.retain(|_, &mut t| t > window_start);
            if let Err(e) = self.save_state(&state) {
                eprintln!("warning: could not persist faucet ledger: {e:#}");
            }
        }
        Ok(json!({
            "ok": true,
            "account": account.to_string(),
            "amount": amount.to_string(),
            "tx_hash": format!("{tx_hash:?}"),
            "included": included,
            "message": if included {
                format!("Sent {amount} units to your account. You can register now.")
            } else {
                format!("Sent {amount} units; the transfer is still landing. Check your balance in a minute.")
            },
        }))
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Deserialize)]
struct ClaimRequest {
    account: String,
    #[serde(default)]
    initial_key: Option<String>,
}

fn respond(stream: &mut TcpStream, status: u16, body: &Value) {
    let text = body.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        429 => "Too Many Requests",
        _ => "Error",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

/// Minimal HTTP/1.1 handling: one request per connection, JSON in and
/// out. The service sits behind the operator's reverse proxy for TLS;
/// it binds loopback by default.
fn handle(service: &Arc<Service>, runtime: &tokio::runtime::Runtime, mut stream: TcpStream) {
    let client_ip = stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
                if buf.len() > 64 * 1024 {
                    return;
                }
            }
            Err(_) => return,
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut parts = head.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let content_length: usize = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length && body.len() < 64 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }

    match (method.as_str(), path.as_str()) {
        ("GET", "/health") => {
            let health = runtime.block_on(service.health());
            respond(&mut stream, 200, &health);
        }
        ("POST", "/claim") => {
            let request: ClaimRequest = match serde_json::from_slice(&body) {
                Ok(r) => r,
                Err(_) => {
                    respond(
                        &mut stream,
                        400,
                        &json!({ "ok": false, "message": "Send JSON with an account id." }),
                    );
                    return;
                }
            };
            let account = match parse_account(&request.account) {
                Ok(a) => a,
                Err(e) => {
                    respond(
                        &mut stream,
                        400,
                        &json!({ "ok": false, "message": format!("That account id is not valid: {e}") }),
                    );
                    return;
                }
            };
            let initial_key = match request.initial_key.as_deref() {
                Some(raw) if !raw.trim().is_empty() => {
                    match SigningKeyState::from_str(raw.trim()) {
                        Ok(key) => Some(key),
                        Err(_) => {
                            respond(
                                &mut stream,
                                400,
                                &json!({ "ok": false, "message": "That initial key is not valid." }),
                            );
                            return;
                        }
                    }
                }
                _ => None,
            };
            // Behind a reverse proxy the real client is the first
            // X-Forwarded-For hop; the operator controls that proxy.
            let client_ip = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.trim()
                        .eq_ignore_ascii_case("x-forwarded-for")
                        .then(|| {
                            value
                                .split(',')
                                .next()
                                .unwrap_or_default()
                                .trim()
                                .to_string()
                        })
                })
                .filter(|ip| !ip.is_empty())
                .unwrap_or(client_ip);
            match runtime.block_on(service.claim(account, initial_key, &client_ip)) {
                Ok(v) => respond(&mut stream, 200, &v),
                Err(message) => respond(
                    &mut stream,
                    429,
                    &json!({ "ok": false, "message": message }),
                ),
            }
        }
        _ => respond(
            &mut stream,
            404,
            &json!({ "ok": false, "message": "Use GET /health or POST /claim." }),
        ),
    }
}

fn main() -> Result<()> {
    let config = Config::from_env()?;
    let service = Arc::new(Service {
        state: Mutex::new(ServiceState::default()),
        claim_lock: tokio::sync::Mutex::new(()),
        config,
    });
    {
        let loaded = service.load_state();
        *service.state.lock().unwrap() = loaded;
    }
    let listener = TcpListener::bind(&service.config.bind)
        .with_context(|| format!("binding {}", service.config.bind))?;
    eprintln!(
        "osm-faucet listening on {} (account {}, claim {} per {}s)",
        service.config.bind,
        service.config.account,
        service.config.rules.amount,
        service.config.rules.period_secs
    );
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let service = Arc::clone(&service);
                // Each connection on its own thread with its own
                // runtime; claims serialize inside the service.
                std::thread::spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("runtime");
                    handle(&service, &runtime, stream);
                });
            }
            Err(e) => eprintln!("accept failed: {e}"),
        }
    }
    Ok(())
}
