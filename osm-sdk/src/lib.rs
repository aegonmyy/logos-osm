//! Reusable SDK for the OpenStreetMap distribution system (LP-0018 / PR #71).
//!
//! The SDK covers the full lifecycle the prize asks for:
//!
//! 1. **Discover** regions from the predefined, non-overlapping set
//!    ([`regions`], appendix A.4 of the prize) with live metadata from
//!    Geofabrik's index;
//! 2. **Host**: download a region's `.osm.pbf` from Geofabrik, verify it
//!    against Geofabrik's published MD5, and store it in Logos Storage;
//! 3. **Register** the snapshot on the LEZ registry program (single or
//!    batch), making it queryable by region / parent / CID;
//! 4. **Consume**: download from Logos Storage (Geofabrik fallback),
//!    re-verify the MD5, import locally, and check for updates.
//!
//! ## Two entry points
//!
//! Most integrations want only one of these:
//!
//! - **Consuming** — [`registry::resolve_region`] turns a region into the CID
//!   and metadata the registry records for it on-chain, and
//!   [`registry::all_regions`] / [`registry::children_of`] enumerate the set.
//!   This path needs no wallet, no storage node, and no registration, which
//!   is what lets a viewer or a small Basecamp module embed the SDK without
//!   taking on an operator's burden. Worked example: `README.md`.
//! - **Hosting** — [`OsmClient`] downloads from Geofabrik, verifies the
//!   published MD5, stores to Logos Storage, and
//!   [`registry::build_register_region`] builds the registration for a wallet
//!   to submit. This is the distribution app's path.
//!
//! Layout:
//! - [`regions`] — the frozen region set + Geofabrik URL layout;
//! - `geofabrik` — index fetch/parse, `.md5` fetch/parse (hash + version),
//!   streaming PBF download;
//! - `verify` — streaming MD5 of a downloaded file;
//! - `storage` — Logos Storage (Codex) streaming put/get;
//! - `registry` — the LEZ program client (deploy, register, query).
//!
//! Map data is public — nothing here encrypts; the integrity story is the
//! Geofabrik-published MD5 recorded on-chain next to the storage CID.

// `deny` (not `forbid`) so the C-ABI boundary in `ffi` — the one place that
// must touch raw pointers — can allow it locally with justification.
#![deny(unsafe_code)]

pub mod faucet;
pub mod ffi;
pub mod geofabrik;
pub mod osm;
pub mod progress;
pub mod regions;
pub mod registry;
pub mod retry;
pub mod storage;
pub mod verify;

pub use osm::{BulkHostReport, HostedSnapshot, ImportSummary, OsmClient, UpdateStatus};
pub use progress::{is_cancelled, Cancelled, JobProgress, Phase, Progress};
