# Registrar faucet

A fresh registrar account cannot pay its first registration fee. The
faucet pays one fixed top-up so a new user can connect Wallez, claim,
and anchor a region without bridging tokens first.

## Rules

- **10,000,000 units per claim**, one claim per account per 24 hours.
- Only accounts whose balance is **below 10,000,000** may claim: the
  faucet tops up new registrars, it does not enrich funded accounts.
- Claims stop while the faucet balance cannot cover a claim plus a
  10,000,000 reserve for its own transfer fees, and refuse with a plain
  sentence instead of failing mid-transfer.
- At most **100 claims per 24 hours** across all accounts, and one
  claim per client IP per 24 hours.
- A refused or failed claim does not burn the account's period; the
  ledger is recorded only after the transfer is submitted.

The decision logic is `osm-sdk/src/faucet.rs` (unit-tested); the
service is the `osm-faucet` binary in the same crate.

## Wallet

The faucet uses a **dedicated wallet**, separate from every other
wallet the operator holds:

1. Create a fresh LEZ wallet for the faucet (for example with the LEZ
   wallet CLI) in its own directory, mode `700`, files mode `600`.
2. Fund it by **bridging from the operator's mining wallet** (the
   channel-deposit flow in the LEZ wallet docs: metadata is
   `0100<initial_key>` for the faucet account). Start small — the
   initial funding covers a handful of claims plus fees — and top up
   as claims arrive. Never fund it from a wallet that must stay
   unlinked from the app, and never put faucet keys in the app package,
   the repository, or the catalog.
3. Keep a backup archive of the wallet directory (mode `600`) with the
   operator's other wallet backups, and download it offline.

## Running the service

```sh
cargo build --release -p logos-osm --bin osm-faucet

FAUCET_WALLET_DIR=/srv/osm-faucet/wallet \
FAUCET_ACCOUNT=Public/<faucet-account-base58> \
FAUCET_PASSWORD_FILE=/srv/osm-faucet/wallet.pass \
FAUCET_BIND=127.0.0.1:8787 \
./target/release/osm-faucet
```

| Variable | Meaning |
|---|---|
| `FAUCET_WALLET_DIR` | Faucet wallet directory (`wallet_config.json` + `storage.json`, or `config.json` + `storage`) |
| `FAUCET_ACCOUNT` | Faucet public account, base58 (with or without `Public/`) or hex |
| `FAUCET_PASSWORD_FILE` | Mode-`600` file holding the wallet password |
| `FAUCET_BIND` | Listen address, default `127.0.0.1:8787` |
| `FAUCET_SEQUENCER` | LEZ sequencer URL, default the public testnet |
| `FAUCET_LEDGER` | Claim-ledger path, default `<wallet dir>/faucet-ledger.json` |
| `FAUCET_AMOUNT` | Claim amount override (also sets threshold and reserve) |
| `FAUCET_PERIOD_SECS` | Claim period override |
| `FAUCET_MAX_PER_PERIOD` | Global per-period claim cap override |

Put the service behind a reverse proxy and point the app at it with
the faucet URL in advanced settings (or `OSM_FAUCET_URL`). The
service reads the client IP from `X-Forwarded-For` when present, so
only expose it through a proxy that sets that header itself.

## Hosted endpoint (temporary)

The app ships with a default faucet URL so Claim works out of the
box: `http://103.45.247.114:8085`, served by
`scripts/public-faucet-proxy.py` in front of the loopback service
(`127.0.0.1:8787`, systemd user units `osm-faucet` and
`osm-faucet-proxy`). The proxy forwards only `GET /health` and
`POST /claim`, caps bodies at 4 KiB, rate-limits per client IP
(10 claims/hour, 120 health/minute), and overwrites
`X-Forwarded-For` with the real client IP. Plain HTTP because the
host has no domain or certificate; the payload is a public account
id and a public claim result, no keys cross it. The host VPS
expires **2026-12-29**: a replacement endpoint (ideally TLS) is
owed before then, and the app default must move with it. Advanced
settings override the default; clearing the field disables the
faucet.

## API

`GET /health` returns `{ ok, faucet_account, balance, amount,
period_secs, message }`.

`POST /claim` with `{ "account": "Public/<base58>" }` pays the claim
and returns `{ ok, account, amount, tx_hash, included, message }`.
For an account that has never received funds, include
`"initial_key": "<66 hex chars>"` — the native-token program needs it
to name a brand-new account. Refusals return HTTP 429 with
`{ ok: false, message }`, one plain sentence the app shows as-is.

The app supplies the initial key itself when the registrar is an
app-wallet account (the wallet holds it; it is a public key state,
not a secret). WallezKit exposes no initial key for a connected
Wallez account, so a brand-new Wallez registrar that has never
received funds cannot claim yet: the faucet refuses with the
initial-key sentence above. That gap closes when Wallez exposes the
account's initial key to dApps, or when the account first receives
funds another way.
