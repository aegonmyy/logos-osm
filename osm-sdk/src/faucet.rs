//! Faucet claim rules for the OpenStreetMap registry app.
//!
//! A new registrar account needs a small native-token balance before it
//! can pay the fee on its first registration. The faucet service
//! (`osm-faucet` binary) holds a dedicated wallet — funded by bridging
//! from the operator's mining wallet, never shipped in the app package —
//! and sends one fixed claim per account per period. This module is the
//! pure decision logic the service enforces, kept separate from the HTTP
//! and wallet plumbing so the rules are unit-testable headlessly:
//!
//! - one claim of [`FAUCET_CLAIM_AMOUNT`] per account per
//!   [`FAUCET_PERIOD_SECS`];
//! - only accounts below [`FAUCET_BALANCE_THRESHOLD`] may claim, so the
//!   faucet tops up new registrars instead of enriching funded ones;
//! - the faucet keeps a reserve: claims stop while its balance cannot
//!   cover a claim plus [`FAUCET_RESERVE`], so a drained faucet fails
//!   plainly instead of half-paying fees;
//! - a global per-period cap bounds the damage from account churn (the
//!   service adds a per-IP limit on top).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Native-token units sent per claim.
pub const FAUCET_CLAIM_AMOUNT: u128 = 10_000_000;
/// Seconds between claims for one account (and the global-cap window).
pub const FAUCET_PERIOD_SECS: u64 = 24 * 60 * 60;
/// An account may claim only while its balance is below this: one claim
/// is enough to register, so a funded account does not need another.
pub const FAUCET_BALANCE_THRESHOLD: u128 = FAUCET_CLAIM_AMOUNT;
/// Balance the faucet keeps back for its own transfer fees.
pub const FAUCET_RESERVE: u128 = FAUCET_CLAIM_AMOUNT;
/// Most claims the faucet pays in one period, across all accounts.
pub const FAUCET_MAX_CLAIMS_PER_PERIOD: usize = 100;

/// Tunable faucet rules. Defaults are the constants above; the service
/// may override them from its environment, the app never does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaucetRules {
    pub amount: u128,
    pub period_secs: u64,
    pub balance_threshold: u128,
    pub reserve: u128,
    pub max_claims_per_period: usize,
}

impl Default for FaucetRules {
    fn default() -> Self {
        Self {
            amount: FAUCET_CLAIM_AMOUNT,
            period_secs: FAUCET_PERIOD_SECS,
            balance_threshold: FAUCET_BALANCE_THRESHOLD,
            reserve: FAUCET_RESERVE,
            max_claims_per_period: FAUCET_MAX_CLAIMS_PER_PERIOD,
        }
    }
}

/// Why a claim was refused, in plain language the app can show as-is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimRefusal {
    /// This account claimed inside the current period.
    AlreadyClaimed { retry_after_secs: u64 },
    /// The account already holds at least the threshold.
    BalanceTooHigh { balance: u128 },
    /// The faucet cannot cover a claim plus its reserve.
    FaucetLow { faucet_balance: u128 },
    /// The global per-period cap is reached.
    PeriodCapReached,
}

impl ClaimRefusal {
    /// One plain sentence for the user.
    #[must_use]
    pub fn plain(&self) -> String {
        match self {
            Self::AlreadyClaimed { retry_after_secs } => format!(
                "This account already claimed from the faucet. Try again in about {} hour(s).",
                retry_after_secs.div_ceil(3600).max(1)
            ),
            Self::BalanceTooHigh { .. } => {
                "This account already has enough balance to register, so the faucet will not top it up.".to_string()
            }
            Self::FaucetLow { .. } => {
                "The faucet is low on funds right now. Try again later.".to_string()
            }
            Self::PeriodCapReached => {
                "The faucet has paid out its limit for today. Try again tomorrow.".to_string()
            }
        }
    }
}

/// Record of paid claims, persisted by the service between restarts.
/// Keys are account ids in the base58 form wallets display.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ClaimLedger {
    /// Account -> unix time of its last paid claim.
    pub last_claim: HashMap<String, u64>,
    /// Unix times of recent paid claims, for the global cap. Pruned to
    /// the current window on every decision.
    pub recent: Vec<u64>,
}

impl ClaimLedger {
    /// Decide a claim without recording it. `now` is unix seconds;
    /// balances are native-token units read from the sequencer.
    pub fn decide(
        &self,
        rules: &FaucetRules,
        account: &str,
        account_balance: u128,
        faucet_balance: u128,
        now: u64,
    ) -> Result<u128, ClaimRefusal> {
        if let Some(&last) = self.last_claim.get(account) {
            let elapsed = now.saturating_sub(last);
            if elapsed < rules.period_secs {
                return Err(ClaimRefusal::AlreadyClaimed {
                    retry_after_secs: rules.period_secs - elapsed,
                });
            }
        }
        if account_balance >= rules.balance_threshold {
            return Err(ClaimRefusal::BalanceTooHigh {
                balance: account_balance,
            });
        }
        if faucet_balance < rules.amount.saturating_add(rules.reserve) {
            return Err(ClaimRefusal::FaucetLow { faucet_balance });
        }
        let window_start = now.saturating_sub(rules.period_secs);
        let in_window = self.recent.iter().filter(|&&t| t > window_start).count();
        if in_window >= rules.max_claims_per_period {
            return Err(ClaimRefusal::PeriodCapReached);
        }
        Ok(rules.amount)
    }

    /// Record a paid claim. Call only after the transfer is submitted;
    /// a refused or failed claim must not burn the account's period.
    pub fn record(&mut self, rules: &FaucetRules, account: &str, now: u64) {
        self.last_claim.insert(account.to_string(), now);
        self.recent.push(now);
        let window_start = now.saturating_sub(rules.period_secs);
        self.recent.retain(|&t| t > window_start);
        // Accounts whose period has fully passed need no entry: dropping
        // them keeps the persisted ledger bounded by one period of claims.
        self.last_claim.retain(|_, &mut t| t > window_start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn funded() -> u128 {
        FAUCET_CLAIM_AMOUNT * 10
    }

    #[test]
    fn first_claim_pays_the_fixed_amount() {
        let ledger = ClaimLedger::default();
        let rules = FaucetRules::default();
        assert_eq!(
            ledger.decide(&rules, "acct-a", 0, funded(), NOW),
            Ok(FAUCET_CLAIM_AMOUNT)
        );
        assert_eq!(FAUCET_CLAIM_AMOUNT, 10_000_000);
    }

    #[test]
    fn one_claim_per_account_per_period() {
        let rules = FaucetRules::default();
        let mut ledger = ClaimLedger::default();
        ledger.record(&rules, "acct-a", NOW);
        // Same account inside the period: refused, with a retry hint.
        match ledger.decide(&rules, "acct-a", 0, funded(), NOW + 60) {
            Err(ClaimRefusal::AlreadyClaimed { retry_after_secs }) => {
                assert_eq!(retry_after_secs, FAUCET_PERIOD_SECS - 60);
            }
            other => panic!("expected AlreadyClaimed, got {other:?}"),
        }
        // A different account is unaffected.
        assert!(ledger
            .decide(&rules, "acct-b", 0, funded(), NOW + 60)
            .is_ok());
        // After the period the same account may claim again.
        assert!(ledger
            .decide(&rules, "acct-a", 0, funded(), NOW + FAUCET_PERIOD_SECS)
            .is_ok());
    }

    #[test]
    fn funded_accounts_do_not_claim() {
        let ledger = ClaimLedger::default();
        let rules = FaucetRules::default();
        // At or above the threshold: refused. Just below: paid.
        assert!(matches!(
            ledger.decide(&rules, "acct-a", FAUCET_BALANCE_THRESHOLD, funded(), NOW),
            Err(ClaimRefusal::BalanceTooHigh { .. })
        ));
        assert!(ledger
            .decide(
                &rules,
                "acct-a",
                FAUCET_BALANCE_THRESHOLD - 1,
                funded(),
                NOW
            )
            .is_ok());
    }

    #[test]
    fn low_faucet_refuses_plainly() {
        let ledger = ClaimLedger::default();
        let rules = FaucetRules::default();
        // Exactly amount+reserve is enough; one unit less is not.
        let enough = FAUCET_CLAIM_AMOUNT + FAUCET_RESERVE;
        assert!(ledger.decide(&rules, "acct-a", 0, enough, NOW).is_ok());
        assert!(matches!(
            ledger.decide(&rules, "acct-a", 0, enough - 1, NOW),
            Err(ClaimRefusal::FaucetLow { .. })
        ));
    }

    #[test]
    fn global_period_cap_bounds_churn() {
        let rules = FaucetRules {
            max_claims_per_period: 2,
            ..FaucetRules::default()
        };
        let mut ledger = ClaimLedger::default();
        ledger.record(&rules, "acct-a", NOW);
        ledger.record(&rules, "acct-b", NOW + 1);
        assert!(matches!(
            ledger.decide(&rules, "acct-c", 0, funded(), NOW + 2),
            Err(ClaimRefusal::PeriodCapReached)
        ));
        // The window slides: a period later the cap is clear again.
        assert!(ledger
            .decide(&rules, "acct-c", 0, funded(), NOW + FAUCET_PERIOD_SECS + 2)
            .is_ok());
    }

    #[test]
    fn ledger_prunes_and_round_trips() {
        let rules = FaucetRules::default();
        let mut ledger = ClaimLedger::default();
        ledger.record(&rules, "acct-a", NOW);
        ledger.record(&rules, "acct-b", NOW + FAUCET_PERIOD_SECS + 1);
        assert!(!ledger.last_claim.contains_key("acct-a"));
        assert!(ledger.last_claim.contains_key("acct-b"));
        let json = serde_json::to_string(&ledger).unwrap();
        let back: ClaimLedger = serde_json::from_str(&json).unwrap();
        assert_eq!(back.last_claim, ledger.last_claim);
        assert_eq!(back.recent, ledger.recent);
    }

    #[test]
    fn refusals_are_plain_sentences() {
        for refusal in [
            ClaimRefusal::AlreadyClaimed {
                retry_after_secs: 3600,
            },
            ClaimRefusal::BalanceTooHigh { balance: 1 },
            ClaimRefusal::FaucetLow { faucet_balance: 0 },
            ClaimRefusal::PeriodCapReached,
        ] {
            let text = refusal.plain();
            assert!(text.ends_with('.'), "{text}");
            assert!(!text.contains("Err"), "{text}");
        }
    }
}
