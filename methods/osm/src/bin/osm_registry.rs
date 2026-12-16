//! LEZ RISC0 guest: the OSM region registry.
//!
//! ## Account model
//!
//! Two families of PDA actors (derived from the program's own account id):
//! - a single **registry** actor (seed [`REGISTRY_SEED`]) holding
//!   [`osm_core::RegistryState`]; and
//! - one **region** actor per predefined region (seed = `SHA-256("osm-region:"
//!   || path)`) holding [`osm_core::RegionEntry`] — the region's mirrors with
//!   full version history.
//!
//! Registration is **permissionless**: any signer may mirror a region. The
//! prize's adoption criteria (multiple distinct registrars per covered region,
//! version advancement over time) are computed directly from these actors, so
//! the chain is the adoption ledger.
//!
//! The guest embeds the frozen region table (`osm_core::set::REGIONS`) and
//! rejects any path outside it, so the chain itself enforces the
//! non-overlapping partition (appendix A.4). `parent` and `level` are taken
//! from the embedded table, never from the client's claim.
//!
//! ## v0.4 actor model
//!
//! One handler serves every actor of this program; the message variant and
//! the receiver decide the role:
//!
//! - `Init` / `RegisterRegion` / `RegisterRegionsBatch` are root messages to
//!   the **registry actor**. The transaction declares the owner/registrar as
//!   a signing mention selecting this program's actor state, which lands in
//!   `ReceiveInput.grants` as a grant over `Actor { registrar, program }`;
//!   the handler asserts that exact grant, so the named registrar really
//!   signed. The registry validates the closed set, updates its own state,
//!   and sends one sync `AppendMirror` per region to that region's actor.
//! - `AppendMirror` is internal. A **region actor** accepts it only when
//!   `from` is the registry actor of the same program, so mirrors cannot be
//!   appended by calling a region actor directly.
//!
//! Sync messages run in the same transaction, so a registration either lands
//! whole (registry count + region mirror) or not at all.

use lee_core::account::{AccountId, Actor, ActorState};
use lee_core::program::{PdaSeed, ReceiveInput, Response, SyncMessage};

use osm_core::set::{Level, REGIONS};
use osm_core::{
    region_seed, Instruction, Mirror, RegionEntry, RegionRegistration, RegistryState, MAX_BATCH,
    MAX_MIRRORS, MAX_REGIONS,
};

/// Fixed PDA seed for the single registry account.
pub const REGISTRY_SEED: [u8; 32] = *b"/OSM/REGISTRY/V1/SEED/0000000000";

/// Accepted `version` range: any YYYYMMDD date. Grouped YYYY_MM_DD for
/// readability; clippy's uniform-grouping rule would obscure the dates.
#[allow(clippy::inconsistent_digit_grouping)]
pub const MIN_VERSION: u32 = 1_970_01_01; // 1970-01-01
#[allow(clippy::inconsistent_digit_grouping)]
pub const MAX_VERSION: u32 = 9_999_12_31; // 9999-12-31

lee_core::actor_entrypoint!(handle_message);

/// Derive the registry PDA account id from the program's own account id.
fn registry_pda_id(program: &AccountId) -> AccountId {
    AccountId::for_public_pda(program, &PdaSeed::new(REGISTRY_SEED))
}

/// Derive a region PDA account id from the program's own account id.
fn region_pda_id(program: &AccountId, region_path: &str) -> AccountId {
    AccountId::for_public_pda(program, &PdaSeed::new(region_seed(region_path)))
}

/// The embedded-table entry for a region path, or panic (reject) if the path
/// is outside the predefined closed set.
fn table_region(path: &str) -> &'static osm_core::set::Region {
    REGIONS
        .iter()
        .find(|r| r.path == path)
        .unwrap_or_else(|| panic!("RegisterRegion: {path} is outside the predefined region set"))
}

/// The embedded-table entry's `(parent, level)` for a region path.
fn require_in_set(path: &str) -> (&'static str, u8) {
    let r = table_region(path);
    let level = match r.level {
        Level::Country => 0u8,
        Level::Subregion => 1u8,
    };
    (r.parent.unwrap_or(""), level)
}

/// Assert the delivery carries a signing grant over `signer`'s actor under
/// this program — i.e. `signer` really signed the transaction. The client
/// declares the signer as an authorizing mention selecting this program's
/// actor state; the runtime turns that signature into this grant.
fn require_signer(input: &ReceiveInput, signer: [u8; 32], what: &str) {
    let actor = Actor::new(
        AccountId::new(signer),
        input.receiver.program_account_id,
    );
    assert!(
        input.grants.contains(&actor),
        "{what}: registrar must sign"
    );
}

/// Assert this delivery reached the registry actor of this program.
fn require_registry_receiver(input: &ReceiveInput) {
    assert_eq!(
        input.receiver.account_id,
        registry_pda_id(&input.receiver.program_account_id),
        "registry account is not the registry PDA"
    );
}

/// Validate one registration's state-independent fields (closed set, version
/// range, canonical source URL) before any state changes or sync sends.
fn validate_registration(registration: &RegionRegistration) {
    let path = registration.region.as_str();
    require_in_set(path);
    assert!(
        (MIN_VERSION..=MAX_VERSION).contains(&registration.version),
        "RegisterRegion: version {version} is not a YYYYMMDD date",
        version = registration.version
    );
    // The stored URL is what makes a mirror auditable, so it is checked
    // against the frozen table rather than trusted: a registration cannot
    // record a pointer at some other extract.
    assert_eq!(
        registration.source_url,
        table_region(path).source_url(),
        "RegisterRegion: source_url is not the canonical URL for {path}"
    );
}

fn handle_message(input: &ReceiveInput, instruction: Instruction) -> Response {
    match instruction {
        Instruction::Init { owner } => {
            require_registry_receiver(input);
            require_signer(input, owner, "Init");
            assert!(
                input.pre_state.is_empty(),
                "Init: registry already initialized"
            );
            Response::set_state(ActorState::from(&RegistryState {
                owner,
                regions: Vec::new(),
                registration_count: 0,
                initialized: 1,
            }))
        }

        Instruction::RegisterRegion {
            registrar,
            registration,
        } => register(input, registrar, vec![registration]),

        Instruction::RegisterRegionsBatch {
            registrar,
            registrations,
        } => {
            let n = registrations.len();
            assert!(
                (1..=MAX_BATCH).contains(&n),
                "RegisterRegionsBatch: need 1..={MAX_BATCH} registrations, got {n}"
            );
            register(input, registrar, registrations)
        }

        Instruction::AppendMirror {
            registrar,
            registration,
        } => append_mirror(input, registrar, registration),
    }
}

/// Registry-actor side of a registration: authorize, validate, record the
/// covered paths and count, then sync one `AppendMirror` to each region
/// actor. All validation happens before the response is built, and sync
/// messages execute in the same transaction, so the registration is atomic.
fn register(
    input: &ReceiveInput,
    registrar: [u8; 32],
    registrations: Vec<RegionRegistration>,
) -> Response {
    require_registry_receiver(input);
    require_signer(input, registrar, "RegisterRegion");
    for r in &registrations {
        validate_registration(r);
    }

    let mut st = RegistryState::try_from(&input.pre_state).expect("registry not initialized");
    assert_eq!(st.initialized, 1, "registry not initialized");
    for r in &registrations {
        if !st.regions.iter().any(|p| p == &r.region) {
            st.regions.push(r.region.clone());
        }
    }
    assert!(
        st.regions.len() <= MAX_REGIONS,
        "registry covers more regions than the predefined set holds"
    );
    st.regions.sort();
    st.registration_count = st
        .registration_count
        .checked_add(registrations.len() as u64)
        .expect("registration counter overflow");

    let program = input.receiver.program_account_id;
    let mut response = Response::set_state(ActorState::from(&st));
    for registration in registrations {
        let region_actor = Actor::new(
            region_pda_id(&program, &registration.region),
            program,
        );
        response = response.send(SyncMessage::new(
            region_actor,
            &Instruction::AppendMirror {
                registrar,
                registration,
            },
        ));
    }
    response
}

/// Region-actor side: append one mirror. Only the registry actor of this
/// same program may send this; a direct call from a transaction or another
/// program is rejected, so registry counts can never diverge from mirrors.
fn append_mirror(
    input: &ReceiveInput,
    registrar: [u8; 32],
    registration: RegionRegistration,
) -> Response {
    let program = input.receiver.program_account_id;
    assert!(
        input.from_own_program(),
        "AppendMirror: only the registry actor may append mirrors"
    );
    assert_eq!(
        input.from.map(|f| f.account_id),
        Some(registry_pda_id(&program)),
        "AppendMirror: only the registry actor may append mirrors"
    );
    validate_registration(&registration);
    let path = registration.region.as_str();
    let (parent, level) = require_in_set(path);
    assert_eq!(
        input.receiver.account_id,
        region_pda_id(&program, path),
        "RegisterRegion: region account is not the PDA for region {path}"
    );

    let mut entry = if input.pre_state.is_empty() {
        RegionEntry {
            region: path.to_string(),
            parent: parent.to_string(),
            level,
            mirrors: Vec::new(),
        }
    } else {
        let e = RegionEntry::try_from(&input.pre_state).expect("region actor holds a different shape");
        assert_eq!(
            e.region, path,
            "RegisterRegion: region account holds a different region"
        );
        e
    };

    entry.mirrors.push(Mirror {
        registrar,
        cid: registration.cid,
        source_url: registration.source_url,
        checksum: registration.checksum,
        version: registration.version,
        timestamp: registration.timestamp,
        hosted: true,
    });
    // Keep mirrors ordered by timestamp (oldest first) for version sorting,
    // and cap retained history at MAX_MIRRORS (prune oldest).
    entry.mirrors.sort_by_key(|m| m.timestamp);
    while entry.mirrors.len() > MAX_MIRRORS {
        entry.mirrors.remove(0);
    }
    Response::set_state(ActorState::from(&entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lee_core::program::ProgramId;
    use osm_core::set::by_path;
    use std::collections::{BTreeSet, HashMap};

    const PROG_ID: ProgramId = [1, 0, 0, 0, 0, 0, 0, 0];
    const OWNER: [u8; 32] = [7; 32];
    const REGISTRAR: [u8; 32] = [9; 32];

    /// The program's own account id, as the host derives it.
    fn program() -> AccountId {
        AccountId::from_builtin_program(PROG_ID)
    }

    fn actor(account_id: AccountId) -> Actor {
        Actor::new(account_id, program())
    }

    fn registration(path: &str, ts: u64) -> RegionRegistration {
        RegionRegistration {
            region: path.into(),
            cid: format!("cid-{path}"),
            source_url: table_region(path).source_url().to_string(),
            checksum: [0xab; 16],
            version: 20260524,
            timestamp: ts,
        }
    }

    /// Deliver one root message to the registry actor as `signer` (or with no
    /// grant when `signer` is None), then execute its sync messages against
    /// the actor-state map exactly as the runtime does.
    fn run(
        signer: Option<[u8; 32]>,
        instruction: Instruction,
        states: &mut HashMap<AccountId, ActorState>,
    ) {
        let receiver = actor(registry_pda_id(&program()));
        let grants: BTreeSet<Actor> = signer
            .map(|s| actor(AccountId::new(s)))
            .into_iter()
            .collect();
        let input = ReceiveInput {
            receiver,
            from: None,
            grants,
            pre_state: states
                .get(&receiver.account_id)
                .cloned()
                .unwrap_or_default(),
            message: borsh::to_vec(&instruction).unwrap(),
        };
        let response = handle_message(&input, instruction);
        if let Some(post) = response.post_state {
            states.insert(receiver.account_id, post);
        }
        for sync in response.sync_messages {
            let msg: Instruction = borsh::from_slice(&sync.message).unwrap();
            let sub = ReceiveInput {
                receiver: sync.to,
                from: Some(receiver),
                grants: sync.grants.clone(),
                pre_state: states
                    .get(&sync.to.account_id)
                    .cloned()
                    .unwrap_or_default(),
                message: sync.message.clone(),
            };
            let sub_response = handle_message(&sub, msg);
            assert!(sub_response.sync_messages.is_empty());
            if let Some(post) = sub_response.post_state {
                states.insert(sync.to.account_id, post);
            }
        }
    }

    fn registry_states() -> HashMap<AccountId, ActorState> {
        let mut states = HashMap::new();
        states.insert(
            registry_pda_id(&program()),
            ActorState::from(&RegistryState {
                owner: OWNER,
                regions: Vec::new(),
                registration_count: 0,
                initialized: 1,
            }),
        );
        states
    }

    fn registry_state(states: &HashMap<AccountId, ActorState>) -> RegistryState {
        RegistryState::try_from(states.get(&registry_pda_id(&program())).unwrap()).unwrap()
    }

    fn region_entry(states: &HashMap<AccountId, ActorState>, path: &str) -> RegionEntry {
        RegionEntry::try_from(states.get(&region_pda_id(&program(), path)).unwrap()).unwrap()
    }

    #[test]
    fn init_binds_owner() {
        let mut states = HashMap::new();
        run(
            Some(OWNER),
            Instruction::Init { owner: OWNER },
            &mut states,
        );
        let st = registry_state(&states);
        assert_eq!(st.owner, OWNER);
        assert_eq!(st.initialized, 1);
        assert_eq!(st.region_count(), 0);
    }

    #[test]
    #[should_panic(expected = "registrar must sign")]
    fn init_without_owner_grant_rejected() {
        let mut states = HashMap::new();
        run(None, Instruction::Init { owner: OWNER }, &mut states);
    }

    #[test]
    fn register_creates_entry_from_embedded_table() {
        let mut states = registry_states();
        run(
            Some(REGISTRAR),
            Instruction::RegisterRegion {
                registrar: REGISTRAR,
                registration: registration("us/california", 100),
            },
            &mut states,
        );
        let entry = region_entry(&states, "us/california");
        assert_eq!(entry.region, "us/california");
        // parent/level come from the table, not the client.
        assert_eq!(entry.parent, "us");
        assert_eq!(entry.level, 1);
        assert_eq!(entry.mirrors.len(), 1);
        assert_eq!(entry.mirrors[0].registrar, REGISTRAR);
        let st = registry_state(&states);
        assert_eq!(st.region_count(), 1);
        assert_eq!(st.registration_count, 1);
    }

    #[test]
    fn second_registrar_appends_and_keeps_history() {
        let mut states = registry_states();
        run(
            Some(REGISTRAR),
            Instruction::RegisterRegion {
                registrar: REGISTRAR,
                registration: registration("germany", 100),
            },
            &mut states,
        );
        run(
            Some([0xdd; 32]),
            Instruction::RegisterRegion {
                registrar: [0xdd; 32],
                registration: RegionRegistration {
                    region: "germany".into(),
                    cid: "cid-v2".into(),
                    source_url: table_region("germany").source_url().to_string(),
                    checksum: [0xcd; 16],
                    version: 20260601,
                    timestamp: 200,
                },
            },
            &mut states,
        );
        let entry = region_entry(&states, "germany");
        assert_eq!(entry.mirrors.len(), 2);
        assert_eq!(entry.mirrors[0].timestamp, 100);
        assert_eq!(entry.mirrors[1].timestamp, 200);
        assert_eq!(entry.registrars().len(), 2);
        assert_eq!(entry.latest_mirror().unwrap().version, 20260601);
        let st = registry_state(&states);
        assert_eq!(st.region_count(), 1, "same region, no double count");
        assert_eq!(st.registration_count, 2);
    }

    #[test]
    #[should_panic(expected = "outside the predefined region set")]
    fn rejects_region_outside_the_closed_set() {
        let mut states = registry_states();
        run(
            Some(REGISTRAR),
            Instruction::RegisterRegion {
                registrar: REGISTRAR,
                registration: RegionRegistration {
                    region: "narnia".into(),
                    cid: "cid".into(),
                    source_url: "https://example.com/narnia.osm.pbf".into(),
                    checksum: [0; 16],
                    version: 20260524,
                    timestamp: 100,
                },
            },
            &mut states,
        );
    }

    #[test]
    #[should_panic(expected = "outside the predefined region set")]
    fn rejects_decomposed_country_files() {
        for d in osm_core::set::DECOMPOSED {
            assert!(by_path(d).is_none());
        }
        let mut states = registry_states();
        run(
            Some(REGISTRAR),
            Instruction::RegisterRegion {
                registrar: REGISTRAR,
                registration: RegionRegistration {
                    region: "us".into(),
                    cid: "cid".into(),
                    source_url: "https://example.com/us.osm.pbf".into(),
                    checksum: [0; 16],
                    version: 20260524,
                    timestamp: 100,
                },
            },
            &mut states,
        );
    }

    #[test]
    #[should_panic(expected = "registrar must sign")]
    fn unsigned_registration_rejected() {
        let mut states = registry_states();
        run(
            None,
            Instruction::RegisterRegion {
                registrar: REGISTRAR,
                registration: registration("germany", 100),
            },
            &mut states,
        );
    }

    #[test]
    #[should_panic(expected = "registrar must sign")]
    fn spoofed_registrar_rejected() {
        // Someone else signed; naming REGISTRAR in the message must not work.
        let mut states = registry_states();
        run(
            Some([0xee; 32]),
            Instruction::RegisterRegion {
                registrar: REGISTRAR,
                registration: registration("germany", 100),
            },
            &mut states,
        );
    }

    #[test]
    #[should_panic(expected = "only the registry actor may append mirrors")]
    fn direct_append_mirror_rejected() {
        // A root AppendMirror straight to a region actor (from: None).
        let receiver = actor(region_pda_id(&program(), "germany"));
        let instruction = Instruction::AppendMirror {
            registrar: REGISTRAR,
            registration: registration("germany", 100),
        };
        let input = ReceiveInput {
            receiver,
            from: None,
            grants: BTreeSet::new(),
            pre_state: ActorState::default(),
            message: borsh::to_vec(&instruction).unwrap(),
        };
        let _ = handle_message(&input, instruction);
    }

    #[test]
    fn batch_registers_multiple_regions() {
        let mut states = registry_states();
        let paths = ["germany", "france", "us/california"];
        let regs: Vec<RegionRegistration> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| registration(p, 100 + i as u64))
            .collect();
        run(
            Some(REGISTRAR),
            Instruction::RegisterRegionsBatch {
                registrar: REGISTRAR,
                registrations: regs,
            },
            &mut states,
        );
        let st = registry_state(&states);
        assert_eq!(st.region_count(), 3);
        assert_eq!(st.registration_count, 3);
        for p in paths {
            assert_eq!(region_entry(&states, p).region, p);
        }
    }

    #[test]
    #[should_panic(expected = "need 1..=24")]
    fn batch_over_cap_rejected() {
        let mut states = registry_states();
        let regs: Vec<RegionRegistration> = (0..=MAX_BATCH)
            .map(|i| registration(REGIONS[i % REGIONS.len()].path, 100))
            .collect();
        run(
            Some(REGISTRAR),
            Instruction::RegisterRegionsBatch {
                registrar: REGISTRAR,
                registrations: regs,
            },
            &mut states,
        );
    }

    #[test]
    fn mirror_history_capped_at_max() {
        let mut states = registry_states();
        for i in 0..(MAX_MIRRORS as u64 + 3) {
            run(
                Some(REGISTRAR),
                Instruction::RegisterRegion {
                    registrar: REGISTRAR,
                    registration: RegionRegistration {
                        region: "kenya".into(),
                        cid: format!("cid-{i}"),
                        source_url: table_region("kenya").source_url().to_string(),
                        checksum: [0; 16],
                        version: 20260101,
                        timestamp: i + 1,
                    },
                },
                &mut states,
            );
        }
        let entry = region_entry(&states, "kenya");
        assert_eq!(entry.mirrors.len(), MAX_MIRRORS);
        // Oldest pruned; the latest is the newest registration.
        assert_eq!(entry.mirrors[0].timestamp, 4);
        assert_eq!(
            entry.latest_mirror().unwrap().timestamp,
            MAX_MIRRORS as u64 + 3
        );
    }
}
