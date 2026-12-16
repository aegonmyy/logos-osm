//! Real guest cycle-count profile for the OSM region-registry program.
//!
//! Runs each instruction's exact on-chain scenario through the local RISC0
//! executor (`ExecutorImpl`, no proving) and reports the session cycle count
//! for each — the numbers behind `docs/CU_COSTS.md`.
//!
//! ## v0.4 shape
//!
//! Under the v0.4 actor model each instruction is one root delivery to the
//! registry actor plus one sync delivery per region actor. This profile
//! measures the root and the syncs separately, then the total a transaction
//! pays, which is the figure that maps to CU.
//!
//! Ignored by default: it needs the `prove` feature build (already enabled in
//! this crate's dev-deps) and takes ~seconds per instruction once compiled.
//!
//! Run:
//!   cargo test -p osm-integration-tests --test cycle_profile -- --nocapture

use std::collections::{BTreeSet, HashMap};

use anyhow::Result;
use lee::program::Program;
use lee_core::account::{AccountId, Actor, ActorState};
use lee_core::from_frame;
use lee_core::program::{PdaSeed, ProgramId, ReceiveInput, Transition};
use risc0_zkvm::{ExecutorEnv, ExecutorImpl};

use osm_core::{
    region_seed, Instruction, Mirror, RegionEntry, RegionRegistration, RegistryState, MAX_BATCH,
};

/// The embedded program id (the exact binary the chain runs).
fn prog() -> ProgramId {
    osm_registry::osm_registry_id()
}

const REGISTRY_SEED: &[u8; 32] = b"/OSM/REGISTRY/V1/SEED/0000000000";
const REGISTRAR: [u8; 32] = [9; 32];

/// The program's own account id, as the chain derives it.
fn program_account() -> AccountId {
    AccountId::from_builtin_program(prog())
}

fn registry_pda() -> AccountId {
    AccountId::for_public_pda(&program_account(), &PdaSeed::new(*REGISTRY_SEED))
}

fn region_account(path: &str) -> AccountId {
    AccountId::for_public_pda(&program_account(), &PdaSeed::new(region_seed(path)))
}

fn actor(account_id: AccountId) -> Actor {
    Actor::new(account_id, program_account())
}

/// One measured execution: user cycles (the guest's own work, no po2 padding)
/// and total cycles (what a prover pays, including padding/segment overhead).
#[derive(Clone, Copy, Debug, Default)]
struct Measured {
    user_cycles: u64,
    total_cycles: u64,
}

impl Measured {
    fn add(self, other: Measured) -> Measured {
        Measured {
            user_cycles: self.user_cycles.saturating_add(other.user_cycles),
            total_cycles: self.total_cycles.saturating_add(other.total_cycles),
        }
    }
}

/// Run one actor delivery through the guest executor.
fn run_delivery(input: &ReceiveInput) -> Result<(Measured, Transition)> {
    let mut builder = ExecutorEnv::builder();
    Program::write_receive_input(input, &mut builder)?;
    let env = builder.build()?;
    let mut exec = ExecutorImpl::from_elf(env, osm_registry::osm_registry_elf())?;
    let session = exec.run()?;
    let measured = Measured {
        user_cycles: session.user_cycles,
        total_cycles: session.total_cycles,
    };
    let journal = session
        .journal
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("session produced no journal"))?;
    let payload = from_frame(&journal.bytes)
        .ok_or_else(|| anyhow::anyhow!("malformed journal frame"))?;
    Ok((measured, borsh::from_slice(payload)?))
}

/// Run a whole instruction the way the chain does: root delivery to the
/// registry actor signed by `signer`, then each sync delivery to its region
/// actor. `states` carries actor pre-states in and post-states out.
/// Returns (root cycles, sync cycles).
fn run_scenario(
    signer: [u8; 32],
    instruction: &Instruction,
    states: &mut HashMap<AccountId, ActorState>,
) -> Result<(Measured, Measured)> {
    let receiver = actor(registry_pda());
    let input = ReceiveInput {
        receiver,
        from: None,
        grants: BTreeSet::from([actor(AccountId::new(signer))]),
        pre_state: states
            .get(&receiver.account_id)
            .cloned()
            .unwrap_or_default(),
        message: borsh::to_vec(instruction)?,
    };
    let (root_m, transition) = run_delivery(&input)?;
    if let Some(post) = transition.response.post_state {
        states.insert(receiver.account_id, post);
    }
    let mut sync_m = Measured::default();
    for sync in transition.response.sync_messages {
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
        let (m, sub_transition) = run_delivery(&sub)?;
        sync_m = sync_m.add(m);
        if let Some(post) = sub_transition.response.post_state {
            states.insert(sync.to.account_id, post);
        }
    }
    Ok((root_m, sync_m))
}

fn report(label: &str, root: Measured, sync: Measured) {
    let total = root.add(sync);
    println!(
        "{label:<34}: root {:>9}u/{:>9}t  sync {:>9}u/{:>9}t  total {:>10} cycles",
        root.user_cycles, root.total_cycles, sync.user_cycles, sync.total_cycles,
        total.total_cycles
    );
}

fn registration(region: &str, version: u32, ts: u64) -> RegionRegistration {
    RegionRegistration {
        region: region.into(),
        cid: format!("cid-{region}"),
        source_url: osm_core::set::by_path(region)
            .map(|r| r.source_url().to_string())
            .unwrap_or_default(),
        checksum: [0x5a; 16],
        version,
        timestamp: ts,
    }
}

#[test]
#[ignore = "heavy local executor build; run explicitly (see docs/CU_COSTS.md)"]
fn cycle_profile_per_instruction() -> Result<()> {
    let owner = [7u8; 32];

    // Init: empty registry actor, owner signs.
    let mut states: HashMap<AccountId, ActorState> = HashMap::new();
    let (root, sync) = run_scenario(owner, &Instruction::Init { owner }, &mut states)?;
    report("Init", root, sync);

    let initialized = RegistryState {
        owner,
        regions: Vec::new(),
        registration_count: 0,
        initialized: 1,
    };

    // RegisterRegion (single, fresh region).
    let mut states = HashMap::from([(registry_pda(), ActorState::from(&initialized))]);
    let (root, sync) = run_scenario(
        REGISTRAR,
        &Instruction::RegisterRegion {
            registrar: REGISTRAR,
            registration: registration("germany", 20260821, 1_788_000_000),
        },
        &mut states,
    )?;
    report("RegisterRegion (fresh)", root, sync);

    // RegisterRegion (append: existing entry with 2 mirrors — the history
    // re-encode cost grows with retained mirrors).
    let existing = RegionEntry {
        region: "germany".into(),
        parent: String::new(),
        level: 0,
        mirrors: vec![
            Mirror {
                registrar: [1; 32],
                cid: "cid-1".into(),
                source_url: "https://download.geofabrik.de/europe/germany-latest.osm.pbf".into(),
                checksum: [0; 16],
                version: 20260701,
                timestamp: 100,
                hosted: true,
            },
            Mirror {
                registrar: [2; 32],
                cid: "cid-2".into(),
                source_url: "https://download.geofabrik.de/europe/germany-latest.osm.pbf".into(),
                checksum: [0; 16],
                version: 20260801,
                timestamp: 200,
                hosted: true,
            },
        ],
    };
    let mut states = HashMap::from([
        (registry_pda(), ActorState::from(&initialized)),
        (region_account("germany"), ActorState::from(&existing)),
    ]);
    let (root, sync) = run_scenario(
        REGISTRAR,
        &Instruction::RegisterRegion {
            registrar: REGISTRAR,
            registration: registration("germany", 20260821, 1_788_000_000),
        },
        &mut states,
    )?;
    report("RegisterRegion (append, 2 mirrors)", root, sync);

    // Batch of 10.
    let batch10: Vec<RegionRegistration> = (0..10)
        .map(|i| {
            registration(
                osm_core::set::REGIONS[i].path,
                20260821,
                1_788_000_000 + i as u64,
            )
        })
        .collect();
    let mut states = HashMap::from([(registry_pda(), ActorState::from(&initialized))]);
    let (root10, sync10) = run_scenario(
        REGISTRAR,
        &Instruction::RegisterRegionsBatch {
            registrar: REGISTRAR,
            registrations: batch10,
        },
        &mut states,
    )?;
    report("RegisterRegionsBatch (x10)", root10, sync10);

    // Batch at the cap (24).
    let batch24: Vec<RegionRegistration> = (0..MAX_BATCH)
        .map(|i| {
            registration(
                osm_core::set::REGIONS[i].path,
                20260821,
                1_788_000_000 + i as u64,
            )
        })
        .collect();
    let mut states = HashMap::from([(registry_pda(), ActorState::from(&initialized))]);
    let (root24, sync24) = run_scenario(
        REGISTRAR,
        &Instruction::RegisterRegionsBatch {
            registrar: REGISTRAR,
            registrations: batch24,
        },
        &mut states,
    )?;
    report("RegisterRegionsBatch (x24, cap)", root24, sync24);

    let total24 = root24.add(sync24);
    println!();
    println!(
        "per-region, batch of 24: {} total cycles (÷24 = {} total/region)",
        total24.total_cycles,
        total24.total_cycles / MAX_BATCH as u64
    );
    Ok(())
}
