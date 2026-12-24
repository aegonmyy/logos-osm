//! The LEZ OSM region-registry client (host side).
//!
//! The registry is the public index of hosted region snapshots: one region
//! PDA per closed-set region holding a [`RegionEntry`] — the append-only
//! [`Mirror`] list of (registrar, CID, MD5, version, timestamp) records.
//! Registration is **permissionless** — any signer may mirror; adoption
//! wants ≥ 3 distinct registrars — so this client takes an explicit
//! registrar account rather than a privileged owner.
//!
//! ## Encoding contract with the guest
//!
//! Under the v0.3 program model the guest decodes its instruction with
//! **borsh** (`osm_core::Instruction`), and each account is addressed by a
//! `ProgramShardSelector` naming the account and the program shard the call
//! writes. This client builds the typed [`Instruction`] and borsh-serializes
//! it, and derives the shard selectors in the order the guest's `plan`
//! expects:
//!
//! - `Init`: `[registry_pda, owner]`
//! - `RegisterRegion`: `[registry_pda, region_pda, registrar]`
//! - `RegisterRegionsBatch`: `[registry_pda, registrar, region_pda_0, …]`
//!
//! [`OsmTxBuilt::selectors`] produces the selector list; the registrar's
//! signature (its presence in the transaction's witness set) is what sets
//! `is_authorized` in the guest's account metadata.
//!
//! ## Queries
//!
//! The registry shards are public; a reader (the CLI, the SDK facade)
//! fetches the account bytes over the wallet/sequencer API and decodes with
//! [`decode_region_entry`] / [`decode_registry_state`]. Query helpers here
//! cover by-region, by-parent (subregion enumeration via the frozen table),
//! and mirror lookup by CID.

use lee_core::account::{AccountId, Actor};
use lee_core::program::PdaSeed;
use wallet::{AccountIdentity, AccountMention};

pub use osm_core::{
    Instruction, Mirror, RegionEntry, RegionRegistration, RegistryState, MAX_BATCH, MAX_MIRRORS,
};

/// The guest's fixed registry PDA seed (must match
/// `methods/osm/src/bin/osm_registry.rs::REGISTRY_SEED`).
pub const REGISTRY_SEED: [u8; 32] = *b"/OSM/REGISTRY/V1/SEED/0000000000";

/// Derive the registry PDA account id for a **deployed** program.
///
/// Under the v0.3 program model a deployed program lives at whatever account
/// address the deployer chose, and the same bytecode may be deployed at
/// several addresses. The PDA family is therefore seeded by the program's
/// *account id*, not by its image id, and the guest agrees: it derives from
/// `PlanInput.self_account_id`, which is the program's own account.
pub fn registry_pda(program_account: &AccountId) -> AccountId {
    AccountId::for_public_pda(program_account, &PdaSeed::new(REGISTRY_SEED))
}

/// Derive a region's PDA account id for `(program_account, region_path)`.
///
/// The seed is `SHA-256("osm-region:" || path)` (see
/// [`osm_core::region_seed`]) — the same derivation the guest asserts on.
pub fn region_pda(program_account: &AccountId, region_path: &str) -> AccountId {
    AccountId::for_public_pda(
        program_account,
        &PdaSeed::new(osm_core::region_seed(region_path)),
    )
}

/// A root message plus the exact actors the transaction must declare,
/// ready for the wallet's public-transaction submission.
///
/// v0.4 actor model: the message is delivered to the registry actor
/// (`accounts[root]`), the registrar is declared as a signing mention
/// selecting this program's actor state (its signature becomes the grant
/// the guest checks), and every region actor the registry will sync
/// `AppendMirror` to is declared unsigned.
#[derive(Clone, Debug)]
pub struct OsmTxBuilt {
    /// The program account (transaction target program).
    pub program_account_id: AccountId,
    /// Account ids declared by the transaction, root first.
    pub accounts: Vec<AccountId>,
    /// PDA admission seed per declared account, parallel to `accounts`:
    /// `Some(seed)` for the registry and region PDAs, `None` for the
    /// signer. A brand-new region PDA is admitted to the transaction only
    /// when its mention carries the seed; without it simulation reverts
    /// with "declared public but not admitted".
    pub seeds: Vec<Option<[u8; 32]>>,
    /// Index of the root actor (the registry PDA) in `accounts`.
    pub root: usize,
    /// The account that must sign (owner for Init, registrar otherwise).
    pub signer: AccountId,
    /// borsh-encoded `osm_core::Instruction` root message.
    pub instruction: Vec<u8>,
}

/// One actor mention in the shape WallezKit's `proposePubTx` takes
/// (evice-labs/e-wallet-kit): the Basecamp app passes the array straight
/// through, and Wallez shows its approval modal before signing with the
/// connected account. Account and program ids are the base58 form wallets
/// display; `seed_hex` carries the PDA admission seed without which a
/// brand-new region PDA reverts simulation as "declared public but not
/// admitted".
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WallezMention {
    /// `"public"` (signs), `"public_no_sign"`, or `"public_pda"`.
    pub kind: String,
    /// The declared account, base58.
    pub account_id: String,
    /// The program whose actor state this mention selects, base58.
    pub program_id: String,
    /// For `public_pda`: the program the PDA is derived under, base58.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pda_program: Option<String>,
    /// For `public_pda`: the 32-byte admission seed, hex.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_hex: Option<String>,
    /// Whether this mention grants authority over the actor state: true
    /// for the signer (by signature) and for PDAs (by seed evidence).
    pub authorizes: bool,
}

/// The unsigned transaction envelope the app hands to WallezKit's
/// `proposePubTx(mentions, calldata_hex, options, callback)`. The core
/// builds it; it never sees a key. `payer_id` is the signer, who also
/// pays the fee.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WallezEnvelope {
    pub mentions: Vec<WallezMention>,
    /// borsh-encoded root message, hex (the `calldataHex` argument).
    pub calldata_hex: String,
    /// Index of the root actor in `mentions` (`options.rootIndex`).
    pub root_index: usize,
    /// Fee payer / signer account, base58 (`options.payerId`).
    pub payer_id: String,
    /// Plain-language summary Wallez shows in its approval modal
    /// (`options.description`).
    pub description: String,
}

impl OsmTxBuilt {
    /// The root actor the message is delivered to.
    #[must_use]
    pub fn root_actor(&self) -> Actor {
        Actor::new(self.accounts[self.root], self.program_account_id)
    }

    /// The WallezKit mentions for this transaction: the signer as a
    /// signing `public` mention, every PDA as `public_pda` carrying its
    /// admission seed, all selecting this program's actor state. This is
    /// the JSON twin of [`OsmTxBuilt::mentions`] — same actors, same
    /// order, same authorization — for a wallet the app does not hold
    /// keys for.
    #[must_use]
    pub fn wallez_mentions(&self) -> Vec<WallezMention> {
        let program = self.program_account_id.to_string();
        self.accounts
            .iter()
            .zip(self.seeds.iter())
            .map(|(a, seed)| {
                if *a == self.signer {
                    WallezMention {
                        kind: "public".to_string(),
                        account_id: a.to_string(),
                        program_id: program.clone(),
                        pda_program: None,
                        seed_hex: None,
                        authorizes: true,
                    }
                } else if let Some(seed) = seed {
                    WallezMention {
                        kind: "public_pda".to_string(),
                        account_id: a.to_string(),
                        program_id: program.clone(),
                        pda_program: Some(program.clone()),
                        seed_hex: Some(hex::encode(seed)),
                        authorizes: true,
                    }
                } else {
                    WallezMention {
                        kind: "public_no_sign".to_string(),
                        account_id: a.to_string(),
                        program_id: program.clone(),
                        pda_program: None,
                        seed_hex: None,
                        authorizes: false,
                    }
                }
            })
            .collect()
    }

    /// The full unsigned envelope for `proposePubTx`, with the approval
    /// description the caller wants Wallez to show.
    #[must_use]
    pub fn wallez_envelope(&self, description: impl Into<String>) -> WallezEnvelope {
        WallezEnvelope {
            mentions: self.wallez_mentions(),
            calldata_hex: hex::encode(&self.instruction),
            root_index: self.root,
            payer_id: self.signer.to_string(),
            description: description.into(),
        }
    }

    /// The wallet mentions for submission: the signer signs selecting this
    /// program's actor state (producing the grant the guest asserts); the
    /// registry and region PDAs are mentioned as public PDAs carrying
    /// their admission seeds, so a region account that does not exist yet
    /// is admitted and created by the transaction instead of reverting
    /// simulation as "declared public but not admitted".
    #[must_use]
    pub fn mentions(&self) -> Vec<AccountMention> {
        self.accounts
            .iter()
            .zip(self.seeds.iter())
            .map(|(a, seed)| {
                let identity = if *a == self.signer {
                    AccountIdentity::Public(*a)
                } else if let Some(seed) = seed {
                    AccountIdentity::PublicPda {
                        program: self.program_account_id,
                        seed: PdaSeed::new(*seed),
                    }
                } else {
                    AccountIdentity::PublicNoSign(*a)
                };
                identity.select_program_actor_state(self.program_account_id)
            })
            .collect()
    }
}

fn words(i: &Instruction) -> Vec<u8> {
    borsh::to_vec(i).expect("osm_core::Instruction serializes with borsh")
}

/// Build `Init`: binds `owner` as the registry authority (provenance only —
/// registration itself stays permissionless).
pub fn build_init(program_account: &AccountId, owner: &AccountId) -> OsmTxBuilt {
    OsmTxBuilt {
        program_account_id: *program_account,
        accounts: vec![registry_pda(program_account), *owner],
        seeds: vec![Some(REGISTRY_SEED), None],
        root: 0,
        signer: *owner,
        instruction: words(&Instruction::Init {
            owner: *owner.value(),
        }),
    }
}

/// Build `RegisterRegion` for one mirror of one region.
pub fn build_register_region(
    program_account: &AccountId,
    registrar: &AccountId,
    registration: &RegionRegistration,
) -> OsmTxBuilt {
    OsmTxBuilt {
        program_account_id: *program_account,
        accounts: vec![
            registry_pda(program_account),
            region_pda(program_account, &registration.region),
            *registrar,
        ],
        seeds: vec![
            Some(REGISTRY_SEED),
            Some(osm_core::region_seed(&registration.region)),
            None,
        ],
        root: 0,
        signer: *registrar,
        instruction: words(&Instruction::RegisterRegion {
            registrar: *registrar.value(),
            registration: registration.clone(),
        }),
    }
}

/// Build `RegisterRegionsBatch` (bulk hosting): 1..=[`MAX_BATCH`]
/// registrations in one transaction.
pub fn build_register_regions_batch(
    program_account: &AccountId,
    registrar: &AccountId,
    registrations: &[RegionRegistration],
) -> OsmTxBuilt {
    assert!(
        (1..=MAX_BATCH).contains(&registrations.len()),
        "batch registration takes 1..={MAX_BATCH} regions, got {}",
        registrations.len()
    );
    let mut accounts = vec![registry_pda(program_account), *registrar];
    let mut seeds = vec![Some(REGISTRY_SEED), None];
    for r in registrations {
        accounts.push(region_pda(program_account, &r.region));
        seeds.push(Some(osm_core::region_seed(&r.region)));
    }
    OsmTxBuilt {
        program_account_id: *program_account,
        accounts,
        seeds,
        root: 0,
        signer: *registrar,
        instruction: words(&Instruction::RegisterRegionsBatch {
            registrar: *registrar.value(),
            registrations: registrations.to_vec(),
        }),
    }
}

/// Resolve a region to the entry the registry records for it on-chain.
///
/// This is the consumer path: a Basecamp module that wants map data needs to
/// turn a region into the CID of the bytes an evaluator (or any reader) can
/// fetch and re-verify. Returns `Ok(None)` when the region holds no
/// registration yet, which is an ordinary answer rather than an error.
///
/// Reads the sequencer's `getAccount` directly, so it needs no wallet and no
/// local storage node.
///
/// ```no_run
/// # async fn demo() -> anyhow::Result<()> {
/// use logos_osm::registry::{resolve_region, RegionEntry};
/// # let program_account = lee_core::account::AccountId::new([0u8; 32]);
/// let entry: Option<RegionEntry> =
///     resolve_region("https://testnet.lez.logos.co", &program_account, "germany").await?;
/// if let Some(e) = entry {
///     if let Some(latest) = e.latest_mirror() {
///         println!("germany is at {} (v{})", latest.cid, latest.version);
///     }
/// }
/// # Ok(()) }
/// ```
pub async fn resolve_region(
    sequencer_url: &str,
    program_account: &AccountId,
    region_path: &str,
) -> anyhow::Result<Option<RegionEntry>> {
    use sequencer_service_rpc::{RpcClient as _, SequencerClientBuilder};

    let client = SequencerClientBuilder::default()
        .build(sequencer_url)
        .map_err(|e| anyhow::anyhow!("sequencer {sequencer_url}: {e}"))?;
    let pda = region_pda(program_account, region_path);
    let account = client
        .get_account(pda)
        .await
        .map_err(|e| anyhow::anyhow!("reading {region_path} from the sequencer: {e}"))?;

    let Some(account) = account else {
        return Ok(None);
    };
    let shard = account.data.actor_state(*program_account);
    if shard.as_ref().is_empty() {
        return Ok(None);
    }
    let entry: RegionEntry = borsh::from_slice(shard.as_ref())
        .map_err(|e| anyhow::anyhow!("decoding {region_path}: {e}"))?;
    Ok(Some(entry))
}

/// Resolve many regions' on-chain entries concurrently — the bulk form of
/// [`resolve_region`], shaped like [`crate::geofabrik::GeofabrikClient::sizes`]
/// (8 requests in flight at a time, the jsonrpsee `HttpClient` cloned per job
/// because it is cheap to clone).
///
/// One region's failed read does not abort the run: that region's result
/// carries the error and the rest still resolve (a partial answer beats none —
/// the same contract `sizes` has for HEAD requests). Output order follows the
/// input order.
pub async fn resolve_regions_bulk(
    sequencer_url: &str,
    program_account: &AccountId,
    region_paths: &[&str],
) -> anyhow::Result<Vec<(String, anyhow::Result<Option<RegionEntry>>)>> {
    use futures::StreamExt as _;
    use sequencer_service_rpc::{RpcClient as _, SequencerClientBuilder};

    let client = SequencerClientBuilder::default()
        .build(sequencer_url)
        .map_err(|e| anyhow::anyhow!("sequencer {sequencer_url}: {e}"))?;
    let prog = *program_account;
    let mut out = futures::stream::iter(region_paths.iter().copied())
        .map(|path| {
            let client = client.clone();
            async move {
                let entry: anyhow::Result<Option<RegionEntry>> = async {
                    let account = client
                        .get_account(region_pda(&prog, path))
                        .await
                        .map_err(|e| anyhow::anyhow!("reading {path} from the sequencer: {e}"))?;
                    let Some(account) = account else {
                        return Ok(None);
                    };
                    let shard = account.data.actor_state(prog);
                    if shard.as_ref().is_empty() {
                        return Ok(None);
                    }
                    Ok(Some(
                        borsh::from_slice(shard.as_ref())
                            .map_err(|e| anyhow::anyhow!("decoding {path}: {e}"))?,
                    ))
                }
                .await;
                (path.to_string(), entry)
            }
        })
        .buffer_unordered(8)
        .collect::<Vec<(String, anyhow::Result<Option<RegionEntry>>)>>()
        .await;
    // buffer_unordered loses input order; the statuses map is keyed by region
    // so order is cosmetic, but a stable output is nicer to diff. Sort back
    // into the requested order.
    let rank: std::collections::HashMap<&str, usize> = region_paths
        .iter()
        .enumerate()
        .map(|(i, p)| (*p, i))
        .collect();
    out.sort_by_key(|(path, _)| rank.get(path.as_str()).copied().unwrap_or(usize::MAX));
    Ok(out)
}

/// Decode a registry account's data bytes.
pub fn decode_registry_state(bytes: &[u8]) -> anyhow::Result<RegistryState> {
    borsh::from_slice(bytes).map_err(|e| anyhow::anyhow!("decoding RegistryState: {e}"))
}

/// Decode a region account's data bytes.
pub fn decode_region_entry(bytes: &[u8]) -> anyhow::Result<RegionEntry> {
    borsh::from_slice(bytes).map_err(|e| anyhow::anyhow!("decoding RegionEntry: {e}"))
}

// ---------------------------------------------------------------------------
// Client-side query views over decoded entries (chain-reader-agnostic)
// ---------------------------------------------------------------------------

/// Query result: one region's on-chain record.
#[derive(Debug, Clone)]
pub struct RegionQuery {
    /// The frozen-table region this entry belongs to (None when the entry's
    /// path is outside the closed set — possible only for a foreign program).
    pub region: Option<&'static crate::regions::Region>,
    /// The decoded on-chain entry.
    pub entry: RegionEntry,
}

impl RegionQuery {
    /// The latest (newest) mirror, if any.
    pub fn latest(&self) -> Option<&Mirror> {
        self.entry.latest_mirror()
    }

    /// Distinct registrars currently mirroring this region (adoption wants
    /// >= 3).
    pub fn registrars(&self) -> Vec<[u8; 32]> {
        self.entry.registrars()
    }

    /// The mirror hosting under `cid`, if any.
    pub fn mirror_by_cid(&self, cid: &str) -> Option<&Mirror> {
        self.entry.mirrors.iter().find(|m| m.cid == cid)
    }
}

/// A query-shaped view of a region with no on-chain data yet (mirrors stay
/// empty); used to enumerate candidates from the frozen table.
pub fn placeholder_entry(region: &'static crate::regions::Region) -> RegionEntry {
    RegionEntry {
        region: region.path.to_string(),
        parent: region.parent.unwrap_or("").to_string(),
        level: if matches!(region.level, crate::regions::Level::Country) {
            0
        } else {
            1
        },
        mirrors: Vec::new(),
    }
}

/// All closed-set regions (the query universe: the chain cannot enumerate
/// accounts by itself — the closed set is what makes exhaustive query
/// possible client-side). Callers filter with [`RegionQuery`] data once
/// fetched.
pub fn all_regions() -> &'static [crate::regions::Region] {
    crate::regions::REGIONS
}

/// All subregions of `parent_path` from the frozen table (the "query by
/// parent" criterion: e.g. every hosted US state).
pub fn children_of(parent_path: &str) -> Vec<&'static crate::regions::Region> {
    crate::regions::children_of(parent_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::by_path;

    /// A deployed program's account id. Under v0.3 this is the address the
    /// deployer chose, so the tests use an arbitrary one.
    fn prog() -> AccountId {
        AccountId::new([7; 32])
    }
    const REGISTRAR: [u8; 32] = [9; 32];

    fn registrar() -> AccountId {
        AccountId::new(REGISTRAR)
    }

    fn registration(path: &str) -> RegionRegistration {
        RegionRegistration {
            region: path.into(),
            cid: "cid0".into(),
            source_url: crate::regions::by_path(path)
                .map(|r| r.source_url().to_string())
                .unwrap_or_default(),
            checksum: [0xab; 16],
            version: 20260821,
            timestamp: 1_787_000_000,
        }
    }

    #[test]
    fn region_pda_is_path_seeded() {
        // Different paths -> different accounts; stable across calls; and
        // distinct from the registry PDA.
        let a = region_pda(&prog(), "germany");
        let b = region_pda(&prog(), "us/california");
        assert_ne!(a, b);
        assert_eq!(a, region_pda(&prog(), "germany"));
        assert_ne!(a, registry_pda(&prog()));
    }

    #[test]
    fn init_accounts_and_words() {
        let owner = registrar();
        let built = build_init(&prog(), &owner);
        assert_eq!(built.accounts.len(), 2);
        assert_eq!(built.accounts[0], registry_pda(&prog()));
        assert_eq!(built.accounts[1], owner);
        assert_eq!(built.program_account_id, prog());
        assert!(!built.instruction.is_empty());
        // Round-trip: the bytes decode back to the same instruction (this is
        // the guest's exact decode path).
        let back: Instruction = borsh::from_slice(&built.instruction).expect("decode init");
        assert_eq!(back, Instruction::Init { owner: REGISTRAR });
    }

    #[test]
    fn register_accounts_and_words() {
        let built = build_register_region(&prog(), &registrar(), &registration("germany"));
        assert_eq!(built.accounts.len(), 3);
        assert_eq!(built.accounts[0], registry_pda(&prog()));
        assert_eq!(built.accounts[1], region_pda(&prog(), "germany"));
        assert_eq!(built.accounts[2], registrar());
        let back: Instruction = borsh::from_slice(&built.instruction).unwrap();
        assert_eq!(
            back,
            Instruction::RegisterRegion {
                registrar: REGISTRAR,
                registration: registration("germany")
            }
        );
    }

    #[test]
    fn batch_accounts_and_words() {
        let regs: Vec<RegionRegistration> = ["germany", "france", "us/california"]
            .iter()
            .map(|p| registration(p))
            .collect();
        let built = build_register_regions_batch(&prog(), &registrar(), &regs);
        assert_eq!(built.accounts.len(), 2 + regs.len());
        assert_eq!(built.accounts[1], registrar());
        for (i, r) in regs.iter().enumerate() {
            assert_eq!(built.accounts[2 + i], region_pda(&prog(), &r.region));
        }
        let back: Instruction = borsh::from_slice(&built.instruction).unwrap();
        match back {
            Instruction::RegisterRegionsBatch {
                registrar,
                registrations,
            } => {
                assert_eq!(registrar, REGISTRAR);
                assert_eq!(registrations, regs);
            }
            other => panic!("wrong instruction {other:?}"),
        }
    }

    #[test]
    #[should_panic(expected = "1..=24")]
    fn batch_over_cap_panics() {
        let regs: Vec<RegionRegistration> = (0..=MAX_BATCH)
            .map(|i| {
                let p = crate::regions::REGIONS[i].path;
                RegionRegistration {
                    region: p.to_string(),
                    ..registration("germany")
                }
            })
            .collect();
        build_register_regions_batch(&prog(), &registrar(), &regs);
    }

    #[test]
    fn mentions_root_and_signer() {
        let built = build_register_region(&prog(), &registrar(), &registration("kenya"));
        assert_eq!(built.root, 0);
        assert_eq!(built.root_actor().account_id, registry_pda(&prog()));
        assert_eq!(built.root_actor().program_account_id, prog());
        let mentions = built.mentions();
        assert_eq!(mentions.len(), 3);
        for (mention, acct) in mentions.iter().zip(built.accounts.iter()) {
            assert_eq!(mention.actor().account_id, *acct);
            assert_eq!(mention.actor().program_account_id, prog());
            // The registrar authorizes by signature; PDAs authorize by
            // seed evidence, which is what admits a brand-new region PDA.
            assert!(mention.authorizes);
        }
    }

    #[test]
    fn entries_roundtrip_through_borsh_decode() {
        let mut entry = placeholder_entry(by_path("germany").unwrap());
        entry.mirrors.push(Mirror {
            registrar: REGISTRAR,
            cid: "cid0".into(),
            source_url: "https://download.geofabrik.de/europe/germany-latest.osm.pbf".into(),
            checksum: [1; 16],
            version: 20260821,
            timestamp: 5,
            hosted: true,
        });
        let bytes = borsh::to_vec(&entry).unwrap();
        let back = decode_region_entry(&bytes).unwrap();
        assert_eq!(back.region, "germany");
        assert_eq!(back.parent, "");
        assert_eq!(back.level, 0);
        assert_eq!(back.registrars().len(), 1);
    }

    #[test]
    fn children_of_enumerates_the_closed_set() {
        let kids = children_of("us");
        assert_eq!(kids.len(), 8);
        assert!(kids.iter().all(|r| r.parent == Some("us")));
        assert!(children_of("narnia").is_empty());
    }

    #[tokio::test]
    async fn bulk_resolve_reports_per_region_errors_offline() {
        // An unreachable sequencer (nothing listens on 127.0.0.1:9) must not
        // abort the bulk read: every region comes back carrying its own
        // error, in the requested order (the sizes contract — a partial
        // answer beats none).
        let out = resolve_regions_bulk("http://127.0.0.1:9/", &prog(), &["germany", "france"])
            .await
            .unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0, "germany");
        assert_eq!(out[1].0, "france");
        assert!(out[0].1.is_err());
        assert!(out[1].1.is_err());
    }

    #[test]
    fn mentions_carry_pda_admission_seeds() {
        // A brand-new region PDA is admitted only when its mention carries
        // the seed; plain PublicNoSign mentions revert simulation with
        // "declared public but not admitted". Every PDA mention in every
        // built transaction must therefore be a PublicPda identity whose
        // derived account equals the declared account.
        let check = |built: &OsmTxBuilt| {
            let mentions = built.mentions();
            assert_eq!(mentions.len(), built.accounts.len());
            for (mention, account) in mentions.iter().zip(built.accounts.iter()) {
                assert_eq!(mention.identity.account_id(), *account);
                if *account == built.signer {
                    assert!(matches!(mention.identity, AccountIdentity::Public(_)));
                } else {
                    assert!(
                        matches!(mention.identity, AccountIdentity::PublicPda { .. }),
                        "PDA mention for {account} must carry its admission seed"
                    );
                }
            }
        };
        check(&build_init(&prog(), &registrar()));
        check(&build_register_region(
            &prog(),
            &registrar(),
            &registration("nigeria"),
        ));
        let regs: Vec<RegionRegistration> = ["nigeria", "china/henan", "ethiopia"]
            .iter()
            .map(|p| registration(p))
            .collect();
        check(&build_register_regions_batch(&prog(), &registrar(), &regs));
    }

    #[test]
    fn wallez_envelope_matches_wallet_mentions() {
        // The envelope the app hands to WallezKit proposePubTx must declare
        // exactly the actors the embedded-wallet path declares, in the
        // same order, with the signer signing and every PDA carrying the
        // seed that derives its account. Checked for Init, single-region,
        // and batch shapes.
        let regs: Vec<RegionRegistration> = ["nigeria", "china/henan"]
            .iter()
            .map(|p| registration(p))
            .collect();
        let builts = [
            build_init(&prog(), &registrar()),
            build_register_region(&prog(), &registrar(), &registration("nigeria")),
            build_register_regions_batch(&prog(), &registrar(), &regs),
        ];
        for built in &builts {
            let env = built.wallez_envelope("Register on OpenStreetMap registry");
            assert_eq!(env.root_index, 0);
            assert_eq!(env.payer_id, registrar().to_string());
            assert_eq!(env.calldata_hex, hex::encode(&built.instruction));
            assert_eq!(env.mentions.len(), built.accounts.len());
            // The root mention is the registry PDA, seed-admitted.
            assert_eq!(env.mentions[0].kind, "public_pda");
            assert_eq!(
                env.mentions[0].account_id,
                registry_pda(&prog()).to_string()
            );
            assert_eq!(
                env.mentions[0].seed_hex.as_deref(),
                Some(hex::encode(REGISTRY_SEED).as_str())
            );
            for (mention, account) in env.mentions.iter().zip(built.accounts.iter()) {
                assert_eq!(mention.account_id, account.to_string());
                assert_eq!(mention.program_id, prog().to_string());
                if *account == built.signer {
                    assert_eq!(mention.kind, "public");
                    assert!(mention.authorizes);
                    assert!(mention.seed_hex.is_none());
                } else {
                    assert_eq!(mention.kind, "public_pda");
                    assert!(mention.authorizes);
                    assert_eq!(
                        mention.pda_program.as_deref(),
                        Some(prog().to_string().as_str())
                    );
                    // The seed in the envelope derives the declared PDA:
                    // this is the admission evidence Wallez forwards.
                    let seed: [u8; 32] = hex::decode(mention.seed_hex.as_ref().unwrap())
                        .unwrap()
                        .try_into()
                        .unwrap();
                    assert_eq!(
                        AccountId::for_public_pda(&prog(), &PdaSeed::new(seed)),
                        *account
                    );
                }
            }
            // The envelope round-trips through JSON unchanged: it crosses
            // the FFI as JSON and QML passes it to proposePubTx as-is.
            let json = serde_json::to_string(&env).unwrap();
            let back: WallezEnvelope = serde_json::from_str(&json).unwrap();
            assert_eq!(back, env);
        }
        // Region seeds are the guest's region seeds, not placeholders.
        let built = build_register_region(&prog(), &registrar(), &registration("nigeria"));
        let env = built.wallez_envelope("x");
        assert_eq!(
            env.mentions[1].seed_hex.as_deref(),
            Some(hex::encode(osm_core::region_seed("nigeria")).as_str())
        );
        assert_eq!(
            env.mentions[1].account_id,
            region_pda(&prog(), "nigeria").to_string()
        );
    }
}
