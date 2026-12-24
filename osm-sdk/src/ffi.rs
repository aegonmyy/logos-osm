// The C ABI is the one place this crate touches raw pointers (the Qt plugin
// passes us `*const c_char` / frees our `*mut c_char` results); the pointers'
// validity is the caller's side of that contract.
#![allow(unsafe_code)]

//! C ABI exposed to the Logos Core Qt plugin (`module/`).
//!
//! The plugin dlopens `liblogos_osm.so` and resolves:
//!   - `logos_osm_version`      -> JSON `{"ok":true,"version":"..."}`
//!   - `logos_osm_invoke`       -> dispatch an OSM op by name + JSON args
//!   - `logos_osm_free_string`  -> free a string returned by the above
//!
//! `invoke` routes to the Rust SDK ([`crate::OsmClient`]). The async SDK ops
//! (Geofabrik download, Logos Storage put/get) run on a private tokio runtime
//! so the C ABI stays synchronous — the Qt plugin calls from a worker thread.
//! Local state is just configuration (endpoints + cache dir + the program
//! binding); the import catalog itself lives in the cache dir, so the app
//! spans multiple invocations exactly like the CLI.
//!
//! Ops (see `dispatch`): `open`, `status`, `regions`, `discover`, `host`,
//! `host_bulk`, `register`, `register_bulk`, `init`, `fetch`, `import`,
//! `update`, `catalog`, `lookup`, `lookup_bulk`. Transactions come back as
//! JSON for the wallet to submit — the FFI never signs or submits (same
//! split as the CLI).

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{json, Value};

use crate::regions::{Level, Region, REGIONS};
use crate::registry::{
    build_init, build_register_region, build_register_regions_batch, OsmTxBuilt,
};
use crate::storage::{
    detect_storage, CodexStorage, FallbackStorage, MemoryStorage, Storage, StorageDetection,
    LOCAL_STORAGE_URL,
};
use crate::OsmClient;
use std::time::Duration;
use wallet::config::{SequencerConnectionData, WalletConfigOverrides};
use wallet::WalletCore;

/// The **image id** of the `osm-registry` guest bytecode, hex (big-endian
/// bytes of the `[u32; 8]` id). Kept in sync with `methods/osm-host`'s
/// `DOCUMENTED_ID_HEX`; the integration-test crate has a consistency test
/// asserting the embedded artifact still hashes to this.
///
/// This is the bytecode identity, not the program's address. Under the v0.3
/// model a deployed program lives at an account the deployer chose, and PDAs
/// and transactions key off that account id (`program_account_hex`), not off
/// this value.
pub const DOCUMENTED_IMAGE_ID_HEX: &str =
    "e4a00dc9c4123cc18bd13ca1e0597cdf6e7d145f51084d11cb3b6404083e324d";

/// Return a heap JSON string the caller must free with `logos_osm_free_string`.
fn to_json(v: Value) -> *mut c_char {
    let s = CString::new(v.to_string()).unwrap_or_else(|_| CString::new("null").unwrap());
    s.into_raw()
}

fn ok(obj: Value) -> *mut c_char {
    to_json(json!({ "ok": true, "result": obj }))
}
fn err(msg: impl Into<String>) -> *mut c_char {
    to_json(json!({ "ok": false, "error": msg.into() }))
}

/// Free a string previously returned by this FFI.
///
/// # Safety
/// `ptr` must be a non-null pointer previously returned by this FFI (or
/// null), and must not have been freed already.
#[no_mangle]
pub unsafe extern "C" fn logos_osm_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    drop(CString::from_raw(ptr));
}

#[no_mangle]
pub extern "C" fn logos_osm_version() -> *mut c_char {
    to_json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "name": env!("CARGO_PKG_NAME"),
    }))
}

// ---------------------------------------------------------------------------
// Config state
// ---------------------------------------------------------------------------

fn default_public_storage_url() -> String {
    std::env::var("OSM_PUBLIC_STORAGE_URL")
        .unwrap_or_else(|_| crate::storage::DEFAULT_PUBLIC_STORAGE_URL.to_string())
}

/// Hosted registrar faucet, so Claim works out of the box. Temporary
/// plain-HTTP endpoint on the same host as the public storage proxy
/// (no domain/certificate there); host expires 2026-12-29, replacement
/// owed before then. Advanced settings (or `OSM_FAUCET_URL`) override,
/// and an explicit clear in advanced settings disables it.
pub const DEFAULT_FAUCET_URL: &str = "http://103.45.247.114:8085";

fn default_faucet_url() -> String {
    std::env::var("OSM_FAUCET_URL").unwrap_or_else(|_| DEFAULT_FAUCET_URL.to_string())
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct AppState {
    storage_url: String,
    geofabrik_url: String,
    cache_dir: String,
    /// In-memory storage (offline demo): nothing persists.
    memory: bool,
    /// The deployed program's account id (hex). Empty until a deployment is
    /// recorded; tx-building ops require it, because v0.3 addresses a program
    /// by its chosen account, not by its image id.
    program_account_hex: String,
    /// LEZ sequencer JSON-RPC endpoint, read by the `lookup` op.
    sequencer_url: String,
    /// The registrar account id (64-hex) used when building registration
    /// transactions. Persisted so the app can re-seed the Connect field after
    /// a restart instead of asking the user to re-paste it every session.
    /// Empty when unset; tx-building ops still take a per-call `registrar_hex`
    /// arg (the app passes the field's current value), so this is purely a
    /// convenience cache, never authoritative.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    registrar_hex: String,
    /// Public read-only Logos Storage endpoint reads fall back to when no
    /// local node answers. Defaults to the verified public endpoint;
    /// advanced settings (or `OSM_PUBLIC_STORAGE_URL`) can repoint or
    /// clear it, and an explicit clear is persisted as empty.
    #[serde(default = "default_public_storage_url")]
    public_storage_url: String,
    /// Faucet service base URL for registrar top-ups. Defaults to the
    /// hosted faucet so Claim works out of the box; advanced settings
    /// (or `OSM_FAUCET_URL`) override, explicit empty disables. State
    /// files written before the default existed omit the field, so
    /// they pick the default up on load. The faucet wallet itself
    /// never ships in the app.
    #[serde(default = "default_faucet_url")]
    faucet_url: String,
    /// Last-known region PBF sizes (bytes). Cached so the app can render the
    /// picker instantly and refresh in the background.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    region_sizes: std::collections::BTreeMap<String, u64>,
    /// Last-known on-chain registration statuses (region -> status object,
    /// the exact shape the `lookup_bulk` op returns). Cached so the Regions
    /// tab renders instantly; `Re-check` refreshes it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    region_statuses: std::collections::BTreeMap<String, Value>,
    state_path: String,
}

impl AppState {
    fn save(&self) -> anyhow::Result<()> {
        let path = PathBuf::from(&self.state_path);
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).ok();
            }
        }
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| anyhow::anyhow!("encoding osm state: {e}"))?;
        std::fs::write(&path, bytes).map_err(|e| anyhow::anyhow!("writing osm state: {e}"))?;
        Ok(())
    }
}

/// Per-session configuration. Logos Core loads multiple modules into one
/// process, and each may call `open` with its own storage/cache config. A
/// single global state meant the second `open` silently overwrote the first,
/// so every op routed through whichever module opened last. Sessions fix
/// that: `open` accepts a `"session"` id, every other op accepts the same
/// optional id, and configs live side by side keyed by it. The C ABI is
/// unchanged; callers that never pass a session id get the original
/// single-state behavior (the most recently opened session).
static SESSIONS: Mutex<Option<HashMap<String, AppState>>> = Mutex::new(None);
static ACTIVE_SESSION: Mutex<String> = Mutex::new(String::new());

// ---------------------------------------------------------------------------
// Background jobs
//
// The RemoteObjects result channel silently drops the result of any op that
// runs longer than roughly a minute (observed: an 8-minute `host` completed
// fully server-side — bytes stored, catalog updated, core idle — while the
// task in the UI stayed "running" forever). It also serializes ops behind
// whatever is running, so one long op starves every other report.
//
// Long ops therefore run as jobs: the op returns a job id immediately (the
// dispatcher is free), the work continues on a std thread against the shared
// tokio runtime, and the UI polls the cheap `job_status` op — which always
// delivers, being milliseconds.
// ---------------------------------------------------------------------------

#[derive(Clone, serde::Serialize)]
struct JobState {
    id: String,
    op: String,
    label: String,
    /// "running" | "cancelling" | "cancelled" | "done" | "error"
    state: String,
    started_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    /// Live progress for streaming jobs (host download/store, fetch). Absent
    /// for instant ops. `job_status` snapshots this into the reply so the UI
    /// can show bytes-so-far while the job runs. Skipped from serialization
    /// (it's a shared atomic cell, not data).
    #[serde(skip)]
    progress: Option<crate::progress::Progress>,
    /// Early result for jobs whose useful output exists before the job
    /// finishes (wallet create/import: the account + mnemonic are saved
    /// on disk before the testnet sync, which can take minutes or fail).
    /// `job_status` snapshots this as `partial_result` while running so
    /// the UI can show the mnemonic immediately instead of losing it to
    /// a later sync failure.
    #[serde(skip)]
    partial: Option<PartialCell>,
}

/// Shared cell a job writes its early (pre-sync) result into.
type PartialCell = Arc<Mutex<Option<Value>>>;

static JOBS: Mutex<Vec<JobState>> = Mutex::new(Vec::new());
static JOB_SEQ: AtomicU64 = AtomicU64::new(0);

fn job_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Long ops are one-at-a-time: the UI's host loop serializes regions, and a
/// second concurrent host/fetch is always an accidental double-fire (a click
/// racing the button's enabled-binding update). The core refuses the
/// duplicate so at most one long job (host OR fetch) runs per module
/// process — also keeps a single download stream against Geofabrik/storage.
fn running_long_job() -> Option<String> {
    // "cancelling" still holds the slot: it frees only when the worker
    // has actually stopped and the job reaches "cancelled".
    JOBS.lock()
        .unwrap()
        .iter()
        .find(|j| {
            (j.state == "running" || j.state == "cancelling") && (j.op == "host" || j.op == "fetch")
        })
        .map(|j| j.id.clone())
}

/// Request cancellation of one running job. Sets the cooperative cancel
/// flag the streaming loops poll; the job moves running -> cancelling ->
/// cancelled (terminal, set by the worker thread when it unwinds).
/// Returns the state after the request, or None for an unknown id.
fn request_cancel(id: &str) -> Option<String> {
    let mut g = JOBS.lock().unwrap();
    let j = g.iter_mut().find(|j| j.id == id)?;
    if j.state == "running" {
        if let Some(p) = &j.progress {
            p.cancel();
        }
        j.state = "cancelling".to_string();
    }
    Some(j.state.clone())
}

fn op_cancel_job(args: &Value) -> *mut c_char {
    let Some(id) = str_arg(args, "job_id") else {
        return err("cancel_job requires job_id");
    };
    match request_cancel(&id) {
        Some(state) => ok(json!({ "job_id": id, "state": state })),
        None => err(format!("unknown job {id}")),
    }
}

/// Register a job, spawn its work, and return the job id. The closure runs
/// on its own thread and may block freely; it must be `Send + 'static`.
/// `progress` is an optional live cell for streaming jobs (host/fetch) that
/// `job_status` snapshots back to the UI; pass `None` for instant ops.
fn spawn_job<F>(
    op: &str,
    label: String,
    progress: Option<crate::progress::Progress>,
    work: F,
) -> String
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    spawn_job_inner(op, label, progress, None, work)
}

fn spawn_job_inner<F>(
    op: &str,
    label: String,
    progress: Option<crate::progress::Progress>,
    partial: Option<PartialCell>,
    work: F,
) -> String
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    let id = format!("job-{}", JOB_SEQ.fetch_add(1, Ordering::Relaxed));
    let cancel_cell = progress.clone();
    {
        let mut g = JOBS.lock().unwrap();
        // Keep the registry bounded: at most 12 finished jobs, oldest first.
        let finished = g.iter().filter(|j| j.state != "running").count();
        let mut to_drop = finished.saturating_sub(12);
        let mut i = 0;
        while i < g.len() && to_drop > 0 {
            if g[i].state != "running" {
                g.remove(i);
                to_drop -= 1;
            } else {
                i += 1;
            }
        }
        g.push(JobState {
            id: id.clone(),
            op: op.to_string(),
            label,
            state: "running".to_string(),
            started_at: job_now(),
            error: None,
            result: None,
            progress,
            partial,
        });
    }
    let done_id = id.clone();
    std::thread::spawn(move || {
        // A panic in the job thread must not leave the job "running"
        // forever — catch it and surface it as the job's error.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
            .unwrap_or_else(|p| Err(format!("job panicked: {p:?}")));
        if let Ok(mut g) = JOBS.lock() {
            if let Some(j) = g.iter_mut().find(|j| j.id == done_id) {
                // Cancellation wins over the outcome: a worker that was
                // asked to stop reports "cancelled" even if its last
                // checkpoint raced with completion.
                if cancel_cell.as_ref().is_some_and(|p| p.is_cancelled()) || j.state == "cancelling"
                {
                    j.state = "cancelled".to_string();
                    j.error = Some("cancelled by user".to_string());
                    j.result = None;
                } else {
                    match outcome {
                        Ok(v) => {
                            j.state = "done".to_string();
                            j.result = Some(v);
                        }
                        Err(e) => {
                            j.state = "error".to_string();
                            j.error = Some(e);
                        }
                    }
                }
            }
        }
    });
    id
}

/// Wallet-mutating ops are single-flight in the core: create, import,
/// finish-setup and signing all open the same wallet files, and two at
/// once can interleave storage saves. The QML disables its buttons
/// while one runs; this is the last line of defense (a second click, a
/// second module, a stale popup). Read-only status is exempt: opening
/// the sealed storage to read the primary account is safe while a sync
/// runs, and "Show my wallet" must never dead-end behind a long sync.
static WALLET_OP_RUNNING: AtomicBool = AtomicBool::new(false);

fn try_acquire_wallet_op() -> bool {
    WALLET_OP_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

fn release_wallet_op() {
    WALLET_OP_RUNNING.store(false, Ordering::SeqCst);
}

/// Spawn a wallet job under the single-flight guard. The work closure
/// receives the partial-result cell to publish its early result (the
/// saved account, and for create the mnemonic) before any sync.
fn spawn_wallet_job<F>(op: &str, label: String, work: F) -> Result<String, String>
where
    F: FnOnce(PartialCell) -> Result<Value, String> + Send + 'static,
{
    if !try_acquire_wallet_op() {
        return Err(
            "Another wallet operation is already running. Wait for it to finish, then try again."
                .to_string(),
        );
    }
    let cell: PartialCell = Arc::new(Mutex::new(None));
    let work_cell = cell.clone();
    let id = spawn_job_inner(op, label, None, Some(cell), move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(work_cell)));
        release_wallet_op();
        match outcome {
            Ok(r) => r,
            Err(p) => Err(format!("job panicked: {p:?}")),
        }
    });
    Ok(id)
}

/// Cheap status snapshot for one job — the op the UI polls.
fn op_job_status(args: &Value) -> *mut c_char {
    let Some(id) = str_arg(args, "job_id") else {
        return err("job_status requires job_id");
    };
    let g = JOBS.lock().unwrap();
    match g.iter().find(|j| j.id == id) {
        Some(j) => {
            let mut v = serde_json::to_value(j).unwrap_or_else(|_| json!({"ok": false}));
            // Vary the reply while running: the transport delivers results
            // via a `lastResult` property that no-ops on a byte-identical
            // value. While a job is running the serialized JobState is
            // otherwise identical poll-to-poll, so the second poll's reply
            // would never reach the UI and the poll loop would stall. Adding
            // elapsed (seconds since start) makes every running reply
            // distinct so the property sync always emits.
            if let Value::Object(ref mut map) = v {
                map.insert(
                    "elapsed".into(),
                    json!(job_now().saturating_sub(j.started_at)),
                );
                // Live byte progress for streaming jobs (host download/store,
                // fetch). Absent for instant ops and for done/error jobs (the
                // final result already carries bytes/cid). `total` is 0 when
                // the transfer had no Content-Length (the UI shows "—").
                if j.state == "running" {
                    if let Some(cell) = &j.partial {
                        if let Ok(guard) = cell.lock() {
                            if let Some(partial) = &*guard {
                                map.insert("partial_result".into(), partial.clone());
                            }
                        }
                    }
                    if let Some(p) = &j.progress {
                        let (phase, done, total) = p.snapshot();
                        map.insert(
                            "progress".into(),
                            json!({
                                "phase": phase,
                                "phase_label": crate::progress::phase_label(phase),
                                "done": done,
                                "total": total,
                            }),
                        );
                    }
                }
            }
            ok(v)
        }
        None => err(format!("unknown job {id}")),
    }
}

fn rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

/// Run an async op on the private runtime, blocking the caller.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    rt().block_on(f)
}

/// The storage backend the app selected at `open` (real node or in-memory).
enum AnyStorage {
    Memory(MemoryStorage),
    Codex(CodexStorage),
    Fallback(FallbackStorage),
}

impl Storage for AnyStorage {
    async fn put_bytes(&self, data: bytes::Bytes) -> anyhow::Result<crate::storage::StoredObject> {
        match self {
            AnyStorage::Memory(s) => s.put_bytes(data).await,
            AnyStorage::Codex(s) => s.put_bytes(data).await,
            AnyStorage::Fallback(s) => s.put_bytes(data).await,
        }
    }
    async fn put_file(
        &self,
        path: &std::path::Path,
    ) -> anyhow::Result<crate::storage::StoredObject> {
        match self {
            AnyStorage::Memory(s) => s.put_file(path).await,
            AnyStorage::Codex(s) => s.put_file(path).await,
            AnyStorage::Fallback(s) => s.put_file(path).await,
        }
    }
    async fn get_bytes(&self, cid: &str) -> anyhow::Result<bytes::Bytes> {
        match self {
            AnyStorage::Memory(s) => s.get_bytes(cid).await,
            AnyStorage::Codex(s) => s.get_bytes(cid).await,
            AnyStorage::Fallback(s) => s.get_bytes(cid).await,
        }
    }
    async fn get_to_file(
        &self,
        cid: &str,
        dest: &std::path::Path,
    ) -> anyhow::Result<crate::geofabrik::DownloadOutcome> {
        match self {
            AnyStorage::Memory(s) => s.get_to_file(cid, dest).await,
            AnyStorage::Codex(s) => s.get_to_file(cid, dest).await,
            AnyStorage::Fallback(s) => s.get_to_file(cid, dest).await,
        }
    }

    fn with_progress(self, p: crate::progress::Progress) -> Self {
        // Only the streaming Codex backend reports; memory buffers, so the
        // cell is dropped (its put/get are instantaneous anyway).
        match self {
            AnyStorage::Memory(s) => AnyStorage::Memory(s.with_progress(p)),
            AnyStorage::Codex(s) => AnyStorage::Codex(s.with_progress(p)),
            AnyStorage::Fallback(s) => AnyStorage::Fallback(s.with_progress(p)),
        }
    }
}

/// Build a lifecycle client from the current state (cheap: config only).
/// Reads fall back to the public node when one is configured; the
/// detected variant below additionally skips a dead local node instead
/// of retrying it first.
fn client(st: &AppState) -> OsmClient<AnyStorage> {
    let storage = if st.memory {
        AnyStorage::Memory(MemoryStorage::new())
    } else if configured_storage_url(st).is_some() {
        // An explicit advanced-settings endpoint is pinned: reads must
        // not silently fall back to the public node, or pointing
        // storage_url at a dead endpoint still "works" via public and
        // the override looks ignored.
        AnyStorage::Codex(CodexStorage::new(primary_storage_url(st)))
    } else if st.public_storage_url.trim().is_empty() {
        AnyStorage::Codex(CodexStorage::new(primary_storage_url(st)))
    } else {
        AnyStorage::Fallback(FallbackStorage::new(
            CodexStorage::new(primary_storage_url(st)),
            Some(CodexStorage::new(&st.public_storage_url)),
        ))
    };
    OsmClient::new(storage, &st.cache_dir).with_geofabrik_base(&st.geofabrik_url)
}

/// The user's pinned advanced-settings endpoint, when they set one.
/// Empty and the standard local URL both mean auto-detect.
fn configured_storage_url(st: &AppState) -> Option<String> {
    let url = st.storage_url.trim().trim_end_matches('/');
    if url.is_empty() || url == LOCAL_STORAGE_URL {
        None
    } else {
        Some(url.to_string())
    }
}

/// The configured storage endpoint, or the standard local one when the
/// field is empty (auto-detect mode).
fn primary_storage_url(st: &AppState) -> String {
    let url = st.storage_url.trim();
    if url.is_empty() {
        LOCAL_STORAGE_URL.to_string()
    } else {
        url.to_string()
    }
}

/// Detect storage (local node, else public fallback, else the pinned
/// advanced endpoint) and build a client that reads from the winner.
/// Writes go to the writable node when one answered; when only the
/// public read-only node answered, `detection.write_url` is `None` and
/// hosting ops refuse plainly before downloading anything.
async fn client_detected(st: &AppState) -> (OsmClient<AnyStorage>, StorageDetection) {
    if st.memory {
        let detection = StorageDetection {
            source: crate::storage::StorageSource::Configured,
            read_url: "memory".to_string(),
            write_url: Some("memory".to_string()),
            local_reachable: false,
            public_reachable: false,
        };
        return (client(st), detection);
    }
    let public = if st.public_storage_url.trim().is_empty() {
        None
    } else {
        Some(st.public_storage_url.as_str())
    };
    let detection = detect_storage(Some(&st.storage_url), public).await;
    let primary = detection
        .write_url
        .clone()
        .unwrap_or_else(|| detection.read_url.clone());
    // Pinned endpoint: no public fallback (see client()).
    let fallback = if detection.source == crate::storage::StorageSource::Configured {
        None
    } else {
        public.map(CodexStorage::new)
    };
    let storage = AnyStorage::Fallback(FallbackStorage::new(CodexStorage::new(primary), fallback));
    (
        OsmClient::new(storage, &st.cache_dir).with_geofabrik_base(&st.geofabrik_url),
        detection,
    )
}

/// Hosting stores bytes on the user's own node; with only the public
/// read-only node answering there is nowhere to write, so refuse before
/// downloading gigabytes.
fn require_storage_write(d: &StorageDetection) -> Result<(), String> {
    if d.write_url.is_some() {
        Ok(())
    } else {
        Err(format!(
            "No local Logos Storage node is answering, so there is nowhere to store the snapshot. {}",
            d.source.plain()
        ))
    }
}

/// The detection as JSON for the app's one storage status line.
fn detection_json(d: &StorageDetection) -> Value {
    json!({
        "source": d.source.as_str(),
        "read_url": d.read_url,
        "write_url": d.write_url,
        "local_reachable": d.local_reachable,
        "public_reachable": d.public_reachable,
        "message": d.source.plain(),
    })
}

/// Resolve the cache/state dir under the Logos data tree when the caller
/// gives no explicit path. Logos ui-host processes export `LOGOS_USER_DIR`
/// (the Basecamp per-user data root); defaulting there means a module that
/// calls `open({})` no longer drops `osm-cache/` and `osm-state.json` into the
/// host process's CWD. When the env var is unset (standalone CLI/tests), the
/// original CWD-relative defaults apply so behavior is unchanged outside Logos.
fn user_dir_base() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("LOGOS_USER_DIR") {
        return Some(PathBuf::from(v));
    }
    // Portable fallback when the host sets no data dir: a stable per-user
    // location instead of the process CWD (which a module host does not
    // keep stable). HOME covers unix, USERPROFILE covers Windows.
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".logos-osm"))
}

/// Resolve a path argument: explicit value wins, else `LOGOS_USER_DIR/<file>`,
/// else the bare filename (CWD-relative, the historical default).
fn resolve_path(explicit: Option<String>, default_file: &str) -> String {
    if let Some(p) = explicit {
        return p;
    }
    match user_dir_base() {
        Some(base) => base.join(default_file).display().to_string(),
        None => default_file.to_string(),
    }
}

/// Resolve which session an op runs against: an explicit `"session"` arg
/// wins, else the most recently opened session (the single-module default).
/// Returns `None` when no session has been opened yet.
fn resolve_session(args: &Value) -> Option<String> {
    if let Some(s) = str_arg(args, "session") {
        if !s.is_empty() {
            return Some(s);
        }
    }
    let active = ACTIVE_SESSION.lock().unwrap();
    if active.is_empty() {
        None
    } else {
        Some(active.clone())
    }
}

/// Run `f` against the session named in `args` (or the active one), holding
/// the sessions lock across the op.
fn with_state<R>(args: &Value, f: impl FnOnce(&mut AppState) -> anyhow::Result<R>) -> *mut c_char
where
    R: serde::Serialize,
{
    let Some(sid) = resolve_session(args) else {
        return err("osm not open: call open first");
    };
    let mut guard = SESSIONS.lock().unwrap();
    let sessions = guard.get_or_insert_with(HashMap::new);
    let Some(st) = sessions.get_mut(&sid) else {
        return err("osm not open: call open first");
    };
    match f(st) {
        Ok(r) => ok(serde_json::to_value(r).unwrap_or(Value::Null)),
        Err(e) => err(format!("{e:#}")),
    }
}

// ---------------------------------------------------------------------------
// Transaction JSON (for the wallet to submit — mirrors the CLI's TxCmd)
// ---------------------------------------------------------------------------

fn parse_account(s: &str) -> anyhow::Result<lee_core::account::AccountId> {
    // Accept EITHER the 32-byte hex form the app uses internally OR the base58
    // Display form a LEZ wallet shows (AccountId::Display is plain base58,
    // bitcoin alphabet, no checksum). A user pasting exactly what their wallet
    // prints should never hit "invalid hex."
    let s = s.trim();
    if s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        let bytes = hex::decode(s).map_err(|e| anyhow::anyhow!("account hex: {e}"))?;
        let arr: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("account id must be 32 bytes, got {}", bytes.len()))?;
        return Ok(lee_core::account::AccountId::new(arr));
    }
    // Otherwise the base58 form wallets display (AccountId implements FromStr).
    s.parse::<lee_core::account::AccountId>()
        .map_err(|e| anyhow::anyhow!("account id must be 32-byte hex or base58: {e}"))
}

/// The configured deployed program account, or an error telling the caller to
/// record one (the address a deploy produced).
fn require_program_account(st: &AppState) -> anyhow::Result<lee_core::account::AccountId> {
    if st.program_account_hex.trim().is_empty() {
        anyhow::bail!(
            "program_account_hex is not set: deploy the program, then open with the account \
             address the deployment returned"
        );
    }
    parse_account(&st.program_account_hex)
}

/// The wallet-submittable form of a built tx: the program account
/// (target), the declared accounts in guest order, the root index, the
/// account that must sign, the borsh-encoded instruction, and the
/// unsigned Wallez envelope (`wallez`) the app passes to WallezKit's
/// `proposePubTx` when a wallet is connected. The embedded-wallet
/// fallback signs the same built tx through `sign_tx`.
fn tx_json_described(
    built: &OsmTxBuilt,
    signer: &lee_core::account::AccountId,
    description: &str,
) -> Value {
    json!({
        "program_account_hex": hex::encode(built.program_account_id.value()),
        "accounts_hex": built
            .accounts
            .iter()
            .map(|a| hex::encode(a.value()))
            .collect::<Vec<_>>(),
        "root": built.root,
        "signer_hex": hex::encode(signer.value()),
        "signer": signer.to_string(),
        "instruction_hex": hex::encode(&built.instruction),
        "encoding": "borsh",
        "wallez": built.wallez_envelope(description),
    })
}

fn region_json(r: &Region) -> Value {
    json!({
        "path": r.path,
        "name": r.name,
        "continent": r.continent,
        "parent": r.parent,
        "level": match r.level { Level::Country => "country", Level::Subregion => "subregion" },
        "pbf_url": r.source_url(),
    })
}

// ---------------------------------------------------------------------------
// Op dispatch
// ---------------------------------------------------------------------------

/// Invoke an OSM operation. `name` and `args_json` are null-terminated UTF-8.
/// Returns a heap JSON string the caller frees with `logos_osm_free_string`.
///
/// # Safety
/// `name` must be a valid null-terminated UTF-8 C string. `args_json`, if
/// non-null, must be a valid null-terminated UTF-8 C string whose contents
/// parse as a JSON object.
#[no_mangle]
pub unsafe extern "C" fn logos_osm_invoke(
    name: *const c_char,
    args_json: *const c_char,
) -> *mut c_char {
    if name.is_null() {
        return err("null op name");
    }
    let name = match CStr::from_ptr(name).to_str() {
        Ok(s) => s.to_string(),
        Err(_) => return err("non-utf8 op name"),
    };
    let args: Value = if args_json.is_null() {
        Value::Object(Default::default())
    } else {
        let raw = CStr::from_ptr(args_json);
        match raw.to_str() {
            Err(_) => return err("non-utf8 args"),
            Ok(s) => serde_json::from_str(s).unwrap_or_else(|_| Value::Object(Default::default())),
        }
    };
    dispatch(&name, &args)
}

/// Dispatch an op and tag the result JSON with the op name. Results are
/// delivered asynchronously (the host copies the return value into the
/// `lastResult` property), so a UI driving several ops at once cannot tell
/// which result belongs to which call. Embedding `"op"` in the payload makes
/// routing reliable regardless of completion order.
fn dispatch(name: &str, args: &Value) -> *mut c_char {
    let raw = dispatch_op(name, args);
    // SAFETY: `raw` was created by `CString::into_raw` in `to_json`/`err` and
    // is not null (to_json always returns a valid pointer).
    let owned = unsafe { CString::from_raw(raw) };
    let parsed: Value = serde_json::from_str(owned.to_str().unwrap_or("{}"))
        .unwrap_or_else(|_| json!({"ok": false, "error": "unparseable core result"}));
    let mut tagged = parsed;
    if let Value::Object(ref mut map) = tagged {
        map.entry("op").or_insert(json!(name));
    }
    to_json(tagged)
}

fn dispatch_op(name: &str, args: &Value) -> *mut c_char {
    match name {
        "version" => to_json(json!({
            "ok": true,
            "version": env!("CARGO_PKG_VERSION"),
            "name": env!("CARGO_PKG_NAME"),
        })),
        "open" => op_open(args),
        "status" => with_state(args, |st| {
            Ok(json!({
                "storage_url": st.storage_url,
                "public_storage_url": st.public_storage_url,
                "faucet_url": st.faucet_url,
                "geofabrik_url": st.geofabrik_url,
                "cache_dir": st.cache_dir,
                "memory_storage": st.memory,
                "program_account_hex": st.program_account_hex,
                "catalog": client(st).catalog().len(),
            }))
        }),
        "regions" => {
            let parent = str_arg(args, "parent");
            let out: Vec<Value> = REGIONS
                .iter()
                .filter(|r| parent.as_deref().is_none_or(|p| r.parent == Some(p)))
                .map(region_json)
                .collect();
            ok(json!({ "regions": out, "count": out.len() }))
        }
        "sizes" => op_sizes(args),
        "job_status" => op_job_status(args),
        "cancel_job" => op_cancel_job(args),
        "discover" => op_discover(args),
        "host" => op_host(args),
        "host_bulk" => op_host_bulk(args),
        "register" => op_register(args),
        "register_bulk" => op_register_bulk(args),
        "init" => op_init(args),
        "fetch" => op_fetch(args),
        "import" => op_import(args),
        "update" => op_update(args),
        "probe_storage" => op_probe_storage(args),
        "storage_status" => op_storage_status(args),
        "faucet_status" => op_faucet_status(args),
        "faucet_claim" => op_faucet_claim(args),
        "sign_tx" => op_sign_tx(args),
        "wallet_create" => op_wallet_create(args),
        "wallet_import" => op_wallet_import(args),
        "wallet_status" => op_wallet_status(args),
        "wallet_ensure_primary" => op_wallet_ensure_primary(args),
        "lookup" => op_lookup(args),
        "lookup_bulk" => op_lookup_bulk(args),
        "geocode" => err("search moved to the osm_search module"),
        "reverse_geocode" => err("search moved to the osm_search module"),
        "search_build" => err("search moved to the osm_search module"),
        "search_index_status" => err("search moved to the osm_search module"),
        "search_snapshot" => err("search moved to the osm_search module"),
        "catalog" => with_state(args, |st| {
            Ok(client(st)
                .catalog()
                .into_iter()
                .map(|c| {
                    json!({
                        "region": c.region,
                        "version": c.version,
                        "cid": c.cid,
                        "md5": hex::encode(c.md5),
                        "path": c.path.display().to_string(),
                        "imported_at": c.imported_at,
                    })
                })
                .collect::<Vec<_>>())
        }),
        // Cancel every running job for real: set each job's cooperative
        // cancel flag, which the download/store streams poll per chunk
        // (and on a timer while stalled) and which is checked before
        // import/catalog writes. Jobs stay in the registry as
        // "cancelling" until their worker unwinds to "cancelled", and
        // the long-job slot frees only then — a new host/fetch started
        // in between is refused, never run concurrently with a dying
        // download writing the same cache file.
        "clear_jobs" => {
            let mut cancelling = 0;
            if let Ok(mut g) = JOBS.lock() {
                for j in g.iter_mut() {
                    // Running wallet jobs are never cancelled or
                    // dropped here: dropping one would orphan its
                    // single-flight guard and lose a created wallet's
                    // mnemonic before the UI ever sees it.
                    if j.state == "running"
                        && !matches!(
                            j.op.as_str(),
                            "wallet_create" | "wallet_import" | "wallet_ensure_primary" | "sign_tx"
                        )
                    {
                        if let Some(p) = &j.progress {
                            p.cancel();
                        }
                        j.state = "cancelling".to_string();
                        cancelling += 1;
                    }
                }
            }
            ok(json!({ "cleared": cancelling, "cancelling": cancelling }))
        }
        other => err(format!("unknown op: {other}")),
    }
}

fn op_open(args: &Value) -> *mut c_char {
    // Default cache/state paths land under LOGOS_USER_DIR (the Basecamp data
    // tree) when the caller gives none and the env var is set, so a module
    // that calls open({}) no longer drops files into the host process CWD.
    // Outside Logos (no LOGOS_USER_DIR) the bare filenames apply, preserving
    // the CLI/tests behavior.
    let state_path = resolve_path(str_arg(args, "state_path"), "osm-state.json");
    let cache_dir = resolve_path(str_arg(args, "cache_dir"), "osm-cache");
    let loaded = std::fs::read(&state_path)
        .ok()
        .and_then(|b| serde_json::from_slice::<AppState>(&b).ok());
    let mut st = loaded.unwrap_or_else(|| AppState {
        // Empty means auto-detect: local node if it answers, else the
        // public read fallback. The URL field lives in advanced settings.
        storage_url: str_arg(args, "storage_url").unwrap_or_default(),
        geofabrik_url: str_arg(args, "geofabrik_url")
            .unwrap_or_else(|| crate::geofabrik::DEFAULT_BASE.to_string()),
        cache_dir: cache_dir.clone(),
        memory: args
            .get("memory")
            .and_then(|m| m.as_bool())
            .unwrap_or(false),
        program_account_hex: String::new(),
        sequencer_url: str_arg(args, "sequencer_url")
            .unwrap_or_else(|| "https://testnet.lez.logos.co".to_string()),
        registrar_hex: String::new(),
        public_storage_url: str_arg(args, "public_storage_url")
            .unwrap_or_else(default_public_storage_url),
        faucet_url: str_arg(args, "faucet_url").unwrap_or_else(default_faucet_url),
        region_sizes: std::collections::BTreeMap::new(),
        region_statuses: std::collections::BTreeMap::new(),
        state_path: state_path.clone(),
    });
    // Refresh any provided config (lets the app re-point at live endpoints).
    if let Some(v) = str_arg(args, "storage_url") {
        st.storage_url = v;
    }
    if let Some(v) = str_arg(args, "public_storage_url") {
        st.public_storage_url = v;
    }
    if let Some(v) = str_arg(args, "faucet_url") {
        st.faucet_url = v;
    }
    if let Some(v) = str_arg(args, "geofabrik_url") {
        st.geofabrik_url = v;
    }
    // Only an explicit cache_dir arg overrides a loaded state's cache dir;
    // the resolved default applies just to freshly-created state.
    if let Some(v) = str_arg(args, "cache_dir") {
        st.cache_dir = v;
    }
    if let Some(v) = args.get("memory").and_then(|m| m.as_bool()) {
        st.memory = v;
    }
    if let Some(v) = str_arg(args, "sequencer_url") {
        st.sequencer_url = v;
    }
    if let Some(v) = str_arg(args, "program_account_hex") {
        // Validate early so a typo can't poison every later tx build.
        if let Err(e) = parse_account(&v) {
            return err(format!("program_account_hex: {e}"));
        }
        st.program_account_hex = v;
    }
    // The registrar id is optional but, when given, must be a well-formed
    // 64-hex account id — refuse to persist a typo that would then poison
    // every later registration the app pre-fills from state.
    if let Some(v) = str_arg(args, "registrar_hex").filter(|s| !s.is_empty()) {
        if let Err(e) = parse_account(&v) {
            return err(format!("registrar_hex: {e}"));
        }
        st.registrar_hex = v;
    }
    st.state_path = state_path;
    let _ = std::fs::create_dir_all(&st.cache_dir);
    let summary = json!({
        "storage_url": st.storage_url,
        "public_storage_url": st.public_storage_url,
        "faucet_url": st.faucet_url,
        "geofabrik_url": st.geofabrik_url,
        "cache_dir": st.cache_dir,
        "memory_storage": st.memory,
        "program_account_hex": st.program_account_hex,
        "registrar_hex": st.registrar_hex,
        "catalog": client(&st).catalog().len(),
        // Cached region sizes so the app can render the picker before the
        // live `sizes` refresh completes (empty until the first fetch).
        "region_sizes": st.region_sizes,
        // Cached on-chain registration statuses, same deal: the Regions tab
        // renders badges from these before the first `lookup_bulk` refresh.
        "region_statuses": st.region_statuses,
    });
    if let Err(e) = st.save() {
        return err(format!("{e:#}"));
    }
    // Store under the caller's session id (default "default"), and make it
    // the active session so ops without an explicit session target it.
    let sid = str_arg(args, "session").unwrap_or_else(|| "default".to_string());
    {
        let mut guard = SESSIONS.lock().unwrap();
        guard
            .get_or_insert_with(HashMap::new)
            .insert(sid.clone(), st);
    }
    *ACTIVE_SESSION.lock().unwrap() = sid;
    ok(summary)
}

/// Clone the session state named in `args` out from under the lock, so async
/// ops (which block on the tokio runtime for seconds) never hold the sessions
/// mutex while they run. `AppState` is config-only (endpoints, cache dir,
/// program id), so a clone is cheap and races with a concurrent `open` are
/// impossible by construction.
fn state_snapshot(args: &Value) -> Option<AppState> {
    let sid = resolve_session(args)?;
    let guard = SESSIONS.lock().unwrap();
    guard.as_ref()?.get(sid.as_str()).cloned()
}

/// Live upstream cross-check of the closed region set (needs network).
fn op_discover(args: &Value) -> *mut c_char {
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let c = client(&st);
    let available = match block_on(c.discover()) {
        Ok(a) => a,
        Err(e) => return err(format!("discover: {e:#}")),
    };
    ok(json!({
        "available": available.len(),
        "total_set": REGIONS.len(),
        "regions": available
            .iter()
            .map(|i| json!({ "path": i.region.path, "pbf_url": i.pbf_url }))
            .collect::<Vec<_>>(),
    }))
}

/// Host one region: download from Geofabrik, verify the published MD5, store
/// in Logos Storage; optionally build the registration tx.
fn op_host(args: &Value) -> *mut c_char {
    let Some(region) = str_arg(args, "region") else {
        return err("host requires region");
    };
    let registrar = match str_arg(args, "registrar_hex") {
        Some(h) => match parse_account(&h) {
            Ok(a) => Some(a),
            Err(e) => {
                return err(format!(
                    "That registrar account ID is not valid ({e}). Check it and try again."
                ))
            }
        },
        None => None,
    };
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    // Job mode: a real host runs minutes (region downloads are 50 MB–6 GB),
    // which outruns the result channel and starves every op queued behind
    // it. Return a job id immediately; the UI polls job_status.
    if args.get("job").and_then(|b| b.as_bool()).unwrap_or(false) {
        // One long job at a time: a second host (or a fetch) while one runs is
        // an accidental double-fire (the UI disables the buttons while a job
        // runs, but a click can race the enabled-binding update). Refuse so at
        // most one download/stream is in flight.
        if let Some(existing) = running_long_job() {
            return err(format!(
                "a long job is already running ({existing}); wait for it to finish, or cancel it (cancel_job / clear tasks) and start a new one once it stops"
            ));
        }
        let job_region = region.clone();
        let job_st = st.clone();
        let job_reg = registrar;
        // Live progress cell: the download/store streams tick it and
        // job_status snapshots it back so the UI can show bytes-so-far.
        let progress = crate::progress::JobProgress::new();
        let p_for_closure = progress.clone();
        let id = spawn_job(
            "host",
            format!("host {job_region}"),
            Some(progress),
            move || {
                let (c, detection) = rt().block_on(client_detected(&job_st));
                require_storage_write(&detection)?;
                let c = c.with_progress(p_for_closure.clone());
                let snap = rt()
                    .block_on(c.host_region(&job_region))
                    .map_err(|e| format!("host {job_region}: {e:#}"))?;
                p_for_closure
                    .check()
                    .map_err(|e| format!("host {job_region}: {e:#}"))?;
                c.catalog_record_hosted(&snap)
                    .map_err(|e| format!("catalog: {e:#}"))?;
                let tx = job_reg.as_ref().and_then(|reg| {
                    let account = require_program_account(&job_st).ok()?;
                    let built = build_register_region(&account, reg, &snap.registration(None));
                    Some(tx_json_described(
                        &built,
                        reg,
                        &format!("Register {} on the OpenStreetMap registry", snap.region),
                    ))
                });
                Ok(json!({
                    "region": snap.region,
                    "cid": snap.cid,
                    "version": snap.version,
                    "bytes": snap.bytes,
                    "md5": hex::encode(snap.checksum),
                    "path": snap.path.display().to_string(),
                    "tx": tx,
                }))
            },
        );
        return ok(json!({ "job_id": id, "op": "host", "region": region }));
    }
    let (c, detection) = block_on(client_detected(&st));
    if let Err(e) = require_storage_write(&detection) {
        return err(e);
    }
    let snap = match block_on(c.host_region(&region)) {
        Ok(s) => s,
        Err(e) => return err(format!("host {region}: {e:#}")),
    };
    if let Err(e) = c.catalog_record_hosted(&snap) {
        return err(format!("catalog: {e:#}"));
    }
    let program_account = match require_program_account(&st) {
        Ok(a) => a,
        Err(e) => return err(format!("{e:#}")),
    };
    let tx = registrar.as_ref().map(|reg| {
        let built = build_register_region(&program_account, reg, &snap.registration(None));
        tx_json_described(
            &built,
            reg,
            &format!("Register {} on the OpenStreetMap registry", snap.region),
        )
    });
    ok(json!({
        "region": snap.region,
        "cid": snap.cid,
        "version": snap.version,
        "bytes": snap.bytes,
        "md5": hex::encode(snap.checksum),
        "path": snap.path.display().to_string(),
        "tx": tx,
    }))
}

/// Live extract sizes (HEAD Content-Length per region), for the app's
/// region picker and cumulative hosting estimates. Takes an optional
/// comma-separated `regions` subset (default: the whole frozen set) and
/// uses the session's Geofabrik base when open, the default otherwise.
fn op_sizes(args: &Value) -> *mut c_char {
    let wanted: Vec<String> = match str_arg(args, "regions") {
        Some(spec) if spec != "all" => spec
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        _ => REGIONS.iter().map(|r| r.path.to_string()).collect(),
    };
    let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
    let base = state_snapshot(args)
        .map(|st| st.geofabrik_url)
        .unwrap_or_else(|| crate::geofabrik::DEFAULT_BASE.to_string());
    let g = crate::geofabrik::GeofabrikClient::with_base(&base);
    let sizes = match block_on(g.sizes(&wanted)) {
        Ok(s) => s,
        Err(e) => return err(format!("sizes: {e:#}")),
    };
    let total: u64 = sizes.iter().map(|(_, n)| *n).sum();
    let have: Vec<&str> = sizes.iter().map(|(id, _)| id.as_str()).collect();
    let missing: Vec<&str> = wanted
        .iter()
        .filter(|r| !have.contains(r))
        .copied()
        .collect();
    let map: std::collections::BTreeMap<&str, u64> =
        sizes.iter().map(|(id, n)| (id.as_str(), *n)).collect();
    // Persist the fresh sizes into the session state so the next `open`
    // returns them (the app renders the picker from the cache instantly and
    // lets this live fetch refresh it). MERGE, not replace: a subset call
    // (`regions: "a,b"`) refreshes only those entries — the rest of the
    // cached map survives, so a subset fetch can no longer shrink the cache
    // (the picker kept losing sizes it already had). Skipped when nothing
    // changed.
    if let Some(mut st) = state_snapshot(args) {
        let mut changed = false;
        for (k, v) in map.iter().map(|(k, v)| (k.to_string(), *v)) {
            if st.region_sizes.insert(k, v) != Some(v) {
                changed = true;
            }
        }
        if changed {
            if let Err(e) = st.save() {
                return err(format!("{e:#}"));
            }
            if let Some(sid) = resolve_session(args) {
                let mut guard = SESSIONS.lock().unwrap();
                if let Some(m) = guard.as_mut() {
                    m.insert(sid, st);
                }
            }
        }
    }
    ok(json!({
        "sizes": map,
        "count": map.len(),
        "requested": wanted.len(),
        "missing": missing,
        "total_bytes": total,
    }))
}

/// Bulk host with per-region opt-out (a skipped region is reported, not an
/// error; per-region failures don't abort the run).
fn op_host_bulk(args: &Value) -> *mut c_char {
    let Some(spec) = str_arg(args, "regions") else {
        return err("host_bulk requires regions (comma-separated or all)");
    };
    let wanted: Vec<String> = if spec == "all" {
        REGIONS.iter().map(|r| r.path.to_string()).collect()
    } else {
        spec.split(',').map(str::trim).map(String::from).collect()
    };
    let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
    let opt_out: Vec<String> = str_arg(args, "opt_out")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let opt_out: Vec<&str> = opt_out.iter().map(String::as_str).collect();
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let (c, detection) = block_on(client_detected(&st));
    if let Err(e) = require_storage_write(&detection) {
        return err(e);
    }
    let report = match block_on(c.host_regions_bulk(&wanted, &opt_out)) {
        Ok(r) => r,
        Err(e) => return err(format!("host_bulk: {e:#}")),
    };
    for s in &report.hosted {
        let _ = c.catalog_record_hosted(s);
    }
    ok(json!({
        "hosted": report
            .hosted
            .iter()
            .map(|s| json!({
                "region": s.region, "cid": s.cid,
                "version": s.version, "bytes": s.bytes,
                "md5": hex::encode(s.checksum),
            }))
            .collect::<Vec<_>>(),
        "skipped": report.skipped,
    }))
}

/// Registration tx for a region already in the local catalog.
fn op_register(args: &Value) -> *mut c_char {
    let Some(region) = str_arg(args, "region") else {
        return err("register requires region");
    };
    let Some(reg_hex) = str_arg(args, "registrar_hex") else {
        return err("register requires registrar_hex (32 bytes hex)");
    };
    let registrar = match parse_account(&reg_hex) {
        Ok(a) => a,
        Err(e) => return err(format!("registrar_hex: {e}")),
    };
    with_state(args, |st| {
        let rec = client(st)
            .catalog()
            .into_iter()
            .find(|c| c.region == region)
            .ok_or_else(|| {
                anyhow::anyhow!("{region} is not in the local catalog (host it first)")
            })?;
        let snap = crate::HostedSnapshot {
            region: rec.region,
            cid: rec
                .cid
                .ok_or_else(|| anyhow::anyhow!("catalog record has no cid"))?,
            checksum: rec.md5,
            version: rec.version,
            bytes: 0,
            path: rec.path,
        };
        let program_account = require_program_account(st)?;
        let built = build_register_region(&program_account, &registrar, &snap.registration(None));
        Ok(tx_json_described(
            &built,
            &registrar,
            &format!("Register {region} on the OpenStreetMap registry"),
        ))
    })
}

/// Batch registration tx (bulk hosting on-chain).
fn op_register_bulk(args: &Value) -> *mut c_char {
    let Some(spec) = str_arg(args, "regions") else {
        return err("register_bulk requires regions (comma-separated)");
    };
    let Some(reg_hex) = str_arg(args, "registrar_hex") else {
        return err("register_bulk requires registrar_hex (32 bytes hex)");
    };
    let registrar = match parse_account(&reg_hex) {
        Ok(a) => a,
        Err(e) => return err(format!("registrar_hex: {e}")),
    };
    let wanted: Vec<String> = spec.split(',').map(str::trim).map(String::from).collect();
    with_state(args, |st| {
        let catalog = client(st).catalog();
        let mut regs = Vec::with_capacity(wanted.len());
        for region in &wanted {
            let rec = catalog
                .iter()
                .find(|c| &c.region == region)
                .ok_or_else(|| anyhow::anyhow!("{region} is not in the local catalog"))?;
            let snap = crate::HostedSnapshot {
                region: rec.region.clone(),
                cid: rec
                    .cid
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("catalog record has no cid"))?,
                checksum: rec.md5,
                version: rec.version,
                bytes: 0,
                path: rec.path.clone(),
            };
            regs.push(snap.registration(None));
        }
        let program_account = require_program_account(st)?;
        let built = build_register_regions_batch(&program_account, &registrar, &regs);
        Ok(tx_json_described(
            &built,
            &registrar,
            &format!(
                "Register {} regions on the OpenStreetMap registry: {}",
                wanted.len(),
                wanted.join(", ")
            ),
        ))
    })
}

/// The registry `Init` tx (deploy-time, once).
fn op_init(args: &Value) -> *mut c_char {
    let Some(owner_hex) = str_arg(args, "owner_hex") else {
        return err("init requires owner_hex (32 bytes hex)");
    };
    let owner = match parse_account(&owner_hex) {
        Ok(a) => a,
        Err(e) => return err(format!("owner_hex: {e}")),
    };
    with_state(args, |st| {
        let program_account = require_program_account(st)?;
        let built = build_init(&program_account, &owner);
        Ok(tx_json_described(
            &built,
            &owner,
            "Initialize the OpenStreetMap registry",
        ))
    })
}

/// Fetch a registered snapshot from Logos Storage (Geofabrik fallback),
/// verify the checksum, import locally.
fn op_fetch(args: &Value) -> *mut c_char {
    let Some(region) = str_arg(args, "region") else {
        return err("fetch requires region");
    };
    let Some(cid) = str_arg(args, "cid") else {
        return err("fetch requires cid (from the registry)");
    };
    let Some(md5_hex) = str_arg(args, "md5_hex") else {
        return err("fetch requires md5_hex (published checksum, hex)");
    };
    let checksum: [u8; 16] = match hex::decode(md5_hex.trim()) {
        Ok(b) => match b.as_slice().try_into() {
            Ok(arr) => arr,
            Err(_) => return err(format!("md5 must be 16 bytes hex, got {} bytes", b.len())),
        },
        Err(e) => return err(format!("md5_hex: {e}")),
    };
    let storage_only = args
        .get("storage_only")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    // Job mode: fetching pulls the full region PBF from Logos Storage —
    // minutes for big regions, which outruns the result channel. Same
    // pattern as `host`: job id now, poll job_status for the outcome.
    if args.get("job").and_then(|b| b.as_bool()).unwrap_or(false) {
        // One long job at a time — same rationale as op_host's guard.
        if let Some(existing) = running_long_job() {
            return err(format!(
                "a long job is already running ({existing}); wait for it to finish, or cancel it (cancel_job / clear tasks) and start a new one once it stops"
            ));
        }
        let (jr, jc, jm) = (region.clone(), cid.clone(), checksum);
        let job_st = st.clone();
        let progress = crate::progress::JobProgress::new();
        let p_for_closure = progress.clone();
        let id = spawn_job("fetch", format!("fetch {jr}"), Some(progress), move || {
            let (c, _detection) = rt().block_on(client_detected(&job_st));
            let c = c.with_progress(p_for_closure);
            let outcome = rt()
                .block_on(c.fetch_snapshot(&jr, &jc, &jm, storage_only))
                .map_err(|e| format!("fetch {jr}: {e:#}"))?;
            let summary = rt()
                .block_on(c.import_local(&jr, &outcome.download.path))
                .map_err(|e| format!("import {jr}: {e:#}"))?;
            Ok(json!({
                "region": summary.region,
                "bytes": summary.bytes,
                "blobs": summary.blobs,
                "md5_verified": hex::encode(summary.md5),
                "path": outcome.download.path.display().to_string(),
                "source": outcome.source.as_str(),
            }))
        });
        return ok(json!({ "job_id": id, "op": "fetch", "region": region }));
    }
    let (c, _detection) = block_on(client_detected(&st));
    let outcome = match block_on(c.fetch_snapshot(&region, &cid, &checksum, storage_only)) {
        Ok(o) => o,
        Err(e) => return err(format!("fetch {region}: {e:#}")),
    };
    let summary = match block_on(c.import_local(&region, &outcome.download.path)) {
        Ok(s) => s,
        Err(e) => return err(format!("import {region}: {e:#}")),
    };
    ok(json!({
        "region": summary.region,
        "bytes": summary.bytes,
        "blobs": summary.blobs,
        "md5_verified": hex::encode(summary.md5),
        "path": outcome.download.path.display().to_string(),
        "source": outcome.source.as_str(),
    }))
}

/// Import a local PBF into the catalog (structure-validated).
fn op_import(args: &Value) -> *mut c_char {
    let Some(region) = str_arg(args, "region") else {
        return err("import requires region");
    };
    let Some(pbf) = str_arg(args, "pbf") else {
        return err("import requires pbf (local file path)");
    };
    // `store: true` runs the FULL local-import workflow (like `host`, but
    // with user-provided bytes): verify the file against Geofabrik's
    // currently-published MD5, store it in Logos Storage, and — with
    // `registrar_hex` — return the registration tx.
    let store = args.get("store").and_then(Value::as_bool).unwrap_or(false);
    let registrar = match str_arg(args, "registrar_hex") {
        Some(h) => match parse_account(&h) {
            Ok(a) => Some(a),
            Err(e) => return err(format!("registrar_hex: {e}")),
        },
        None => None,
    };
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let (c, detection) = block_on(client_detected(&st));
    let path = std::path::Path::new(&pbf);
    if store {
        if let Err(e) = require_storage_write(&detection) {
            return err(e);
        }
        let snap = match block_on(c.host_local(&region, path)) {
            Ok(s) => s,
            Err(e) => return err(format!("import {region}: {e:#}")),
        };
        if let Err(e) = c.catalog_record_hosted(&snap) {
            return err(format!("catalog: {e:#}"));
        }
        let program_account = match require_program_account(&st) {
            Ok(a) => a,
            Err(e) => return err(format!("{e:#}")),
        };
        let tx = registrar.as_ref().map(|reg| {
            let built = build_register_region(&program_account, reg, &snap.registration(None));
            tx_json_described(
                &built,
                reg,
                &format!("Register {} on the OpenStreetMap registry", snap.region),
            )
        });
        ok(json!({
            "region": snap.region,
            "cid": snap.cid,
            "version": snap.version,
            "bytes": snap.bytes,
            "md5": hex::encode(snap.checksum),
            "workflow": "verified+stored",
            "tx": tx,
        }))
    } else {
        match block_on(c.import_local(&region, path)) {
            Ok(s) => ok(json!({
                "region": s.region, "bytes": s.bytes, "blobs": s.blobs,
                "md5": hex::encode(s.md5),
            })),
            Err(e) => err(format!("import: {e:#}")),
        }
    }
}

/// Resolve a region to its on-chain registry entry: the CID, source URL,
/// checksum, version and mirrors recorded for it. This is the consumer path —
/// a Basecamp app that wants map data needs to turn a region into a CID, not
/// to host anything.
///
/// Reads the sequencer directly over JSON-RPC, so it needs no wallet.
fn op_lookup(args: &Value) -> *mut c_char {
    let Some(region) = str_arg(args, "region") else {
        return err("lookup requires region");
    };
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let program_account = match require_program_account(&st) {
        Ok(a) => a,
        Err(e) => return err(format!("{e:#}")),
    };

    let pda = crate::registry::region_pda(&program_account, &region);
    let account = match block_on(async {
        let client = sequencer_service_rpc::SequencerClientBuilder::default()
            .build(st.sequencer_url.clone())
            .map_err(|e| anyhow::anyhow!("sequencer {}: {e}", st.sequencer_url))?;
        use sequencer_service_rpc::RpcClient as _;
        client
            .get_account(pda)
            .await
            .map_err(|e| anyhow::anyhow!("reading {region}: {e}"))
    }) {
        Ok(a) => a,
        Err(e) => return err(format!("{e:#}")),
    };

    let Some(account) = account else {
        return err(format!("{region} is not registered on chain"));
    };
    let shard = account.data.actor_state(program_account);
    if shard.as_ref().is_empty() {
        return err(format!("{region} is not registered on chain"));
    }
    let entry: crate::registry::RegionEntry = match borsh::from_slice(shard.as_ref()) {
        Ok(e) => e,
        Err(e) => return err(format!("decoding {region}: {e}")),
    };
    let latest = entry.latest_mirror();
    ok(json!({
        "region": entry.region,
        "parent": entry.parent,
        "level": entry.level,
        "mirrors": entry.mirrors.len(),
        "registrars": entry.registrars().len(),
        "latest": latest.map(|m| json!({
            "cid": m.cid,
            "source_url": m.source_url,
            "checksum": hex::encode(m.checksum),
            "version": m.version,
            "timestamp": m.timestamp,
        })),
    }))
}

/// Concurrently read the on-chain registration status for many regions —
/// the bulk form of [`op_lookup`], shaped like [`op_sizes`] (optional comma
/// `regions` subset, `"all"`/absent = the whole frozen set; 8 reads in
/// flight). A region whose read fails keeps its `error` field instead of
/// failing the whole op (a partial answer beats none).
///
/// Returns `{ statuses: { <region>: { registered, latest, cid, mirrors,
/// registrars, error? } },
/// count, registered_count, error_count }` and MERGES the statuses into the
/// session state (same merge semantics as the sizes cache: fetched entries
/// update, the rest survive), so the next `open` serves them from disk.
fn op_lookup_bulk(args: &Value) -> *mut c_char {
    let wanted: Vec<String> = match str_arg(args, "regions") {
        Some(spec) if spec != "all" => spec
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        _ => REGIONS.iter().map(|r| r.path.to_string()).collect(),
    };
    let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let program_account = match require_program_account(&st) {
        Ok(a) => a,
        Err(e) => return err(format!("{e:#}")),
    };
    let resolved = match block_on(crate::registry::resolve_regions_bulk(
        &st.sequencer_url,
        &program_account,
        &wanted,
    )) {
        Ok(r) => r,
        Err(e) => return err(format!("lookup_bulk: {e:#}")),
    };
    let mut statuses: serde_json::Map<String, Value> = serde_json::Map::new();
    let mut registered_count = 0u64;
    let mut error_count = 0u64;
    for (region, res) in resolved {
        let entry = match res {
            // An on-chain entry exists: registered. (latest/cid come from the
            // newest mirror; an entry with no mirrors is degenerate but
            // honest to report as registered with no version.)
            Ok(Some(e)) => {
                registered_count += 1;
                let latest = e.latest_mirror();
                json!({
                    "registered": true,
                    "latest": latest.map(|m| m.version.to_string()),
                    "cid": latest.map(|m| m.cid.clone()),
                    "mirrors": e.mirrors.len(),
                    "registrars": e.registrars().len(),
                })
            }
            Ok(None) => json!({
                "registered": false,
                "latest": Value::Null,
                "cid": Value::Null,
                "mirrors": 0,
                "registrars": 0,
            }),
            Err(e) => {
                error_count += 1;
                json!({
                    "registered": false,
                    "latest": Value::Null,
                    "cid": Value::Null,
                    "mirrors": 0,
                    "registrars": 0,
                    "error": format!("{e:#}"),
                })
            }
        };
        statuses.insert(region, entry);
    }
    let result = json!({
        "statuses": statuses,
        "count": statuses.len(),
        "registered_count": registered_count,
        "error_count": error_count,
    });
    // Persist the fresh statuses into the session state (MERGE, not
    // replace — same contract as op_sizes: a subset call refreshes only the
    // fetched regions, so the cache can only grow more current).
    if let Some(mut st) = state_snapshot(args) {
        let mut changed = false;
        if let Value::Object(ref map) = result["statuses"] {
            for (k, v) in map {
                if st.region_statuses.insert(k.clone(), v.clone()) != Some(v.clone()) {
                    changed = true;
                }
            }
        }
        if changed {
            if let Err(e) = st.save() {
                return err(format!("{e:#}"));
            }
            if let Some(sid) = resolve_session(args) {
                let mut guard = SESSIONS.lock().unwrap();
                if let Some(m) = guard.as_mut() {
                    m.insert(sid, st);
                }
            }
        }
    }
    ok(result)
}

/// Check whether a newer snapshot is published upstream.
fn op_update(args: &Value) -> *mut c_char {
    let Some(region) = str_arg(args, "region") else {
        return err("update requires region");
    };
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let c = client(&st);
    match block_on(c.update_check(&region)) {
        Ok(crate::UpdateStatus::UpToDate { local, published }) => {
            ok(json!({ "status": "up_to_date", "local": local, "published": published }))
        }
        Ok(crate::UpdateStatus::UpdateAvailable { local, published }) => {
            ok(json!({ "status": "update_available", "local": local, "published": published }))
        }
        Ok(crate::UpdateStatus::NotImported { published }) => {
            ok(json!({ "status": "not_imported", "local": null, "published": published }))
        }
        Err(e) => err(format!("update: {e:#}")),
    }
}

/// Connect-time health probe: store a tiny blob + fetch it back through the
/// configured storage node, returning reachable + round-trip latency. Lets
/// the Connect tab surface "no Logos Storage node is running at the
/// configured URL" BEFORE a multi-GB host op starts, not minutes into it.
fn op_probe_storage(args: &Value) -> *mut c_char {
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    // Detection first: local node, else public read fallback, else the
    // pinned advanced endpoint. The round-trip write probe only runs
    // against a writable node; the public node is read-only, so probing
    // it with a write would report a healthy fallback as broken.
    let (c, detection) = block_on(client_detected(&st));
    let _ = c;
    let start = std::time::Instant::now();
    if detection.write_url.is_none() {
        return ok(json!({
            "ok": detection.source == crate::storage::StorageSource::Public,
            "latency_ms": start.elapsed().as_millis(),
            "storage": detection_json(&detection),
            "message": detection.source.plain(),
        }));
    }
    let storage = if st.memory {
        AnyStorage::Memory(MemoryStorage::new())
    } else {
        AnyStorage::Codex(CodexStorage::new(
            detection.write_url.clone().unwrap_or_default(),
        ))
    };
    let probe = bytes::Bytes::from_static(b"osm-probe-reachability");
    let stored = match block_on(storage.put_bytes(probe.clone())) {
        Ok(o) => o,
        Err(e) => {
            return ok(json!({
                "ok": false,
                "latency_ms": start.elapsed().as_millis(),
                "storage": detection_json(&detection),
                "error": format!("{e:#}"),
                "message": "Storage node answered detection but refused a test write. Check the node is fully started.",
            }))
        }
    };
    let fetched = match block_on(storage.get_bytes(&stored.cid)) {
        Ok(b) => b,
        Err(e) => {
            return ok(json!({
                "ok": false,
                "latency_ms": start.elapsed().as_millis(),
                "storage": detection_json(&detection),
                "error": format!("stored but fetch failed: {e:#}"),
                "message": "Storage node stored a test blob but could not read it back.",
            }))
        }
    };
    let roundtrip = fetched.as_ref() == probe.as_ref();
    ok(json!({
        "ok": roundtrip,
        "latency_ms": start.elapsed().as_millis(),
        "cid": stored.cid,
        "bytes": fetched.len(),
        "storage": detection_json(&detection),
        "message": detection.source.plain(),
    }))
}

/// Auto-detect storage without writing anything: local node first, then
/// the public read fallback, else the pinned advanced endpoint. Drives
/// the app's one storage status line at startup.
fn op_storage_status(args: &Value) -> *mut c_char {
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    if st.memory {
        return ok(json!({
            "source": "configured",
            "read_url": "memory",
            "write_url": "memory",
            "local_reachable": false,
            "public_reachable": false,
            "message": "Storage: in-memory demo storage.",
        }));
    }
    let public = if st.public_storage_url.trim().is_empty() {
        None
    } else {
        Some(st.public_storage_url.as_str())
    };
    let detection = block_on(detect_storage(Some(&st.storage_url), public));
    ok(detection_json(&detection))
}

/// Faucet service base URL from state, or a plain not-configured error.
/// The faucet wallet lives in the service, never in this app.
fn faucet_base(st: &AppState) -> Result<String, String> {
    let url = st.faucet_url.trim().trim_end_matches('/');
    if url.is_empty() {
        Err("The faucet is not configured yet. Set its URL in advanced settings.".to_string())
    } else {
        Ok(url.to_string())
    }
}

/// Ask the faucet service whether it can pay right now.
fn op_faucet_status(args: &Value) -> *mut c_char {
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let base = match faucet_base(&st) {
        Ok(b) => b,
        Err(e) => return ok(json!({ "configured": false, "message": e })),
    };
    let result = block_on(async {
        reqwest::Client::new()
            .get(format!("{base}/health"))
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| format!("faucet did not answer: {e}"))?
            .json::<Value>()
            .await
            .map_err(|e| format!("faucet sent an unreadable reply: {e}"))
    });
    match result {
        Ok(mut v) => {
            if let Value::Object(ref mut map) = v {
                map.insert("configured".into(), json!(true));
            }
            ok(v)
        }
        Err(e) => ok(json!({ "configured": true, "ok": false, "message": e })),
    }
}

/// Claim one faucet top-up for the registrar account. The service
/// enforces one claim per account per period and the balance threshold;
/// this op only forwards the account id (no keys anywhere near it).
fn op_faucet_claim(args: &Value) -> *mut c_char {
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let account_raw = str_arg(args, "account")
        .or_else(|| str_arg(args, "registrar_hex"))
        .unwrap_or_else(|| st.registrar_hex.clone());
    if account_raw.trim().is_empty() {
        return err(
            "Connect Wallez, use the app wallet, or set a registrar account first, then claim.",
        );
    }
    let account = match parse_account(&account_raw) {
        Ok(a) => a,
        Err(e) => return err(format!("registrar account: {e}")),
    };
    let base = match faucet_base(&st) {
        Ok(b) => b,
        Err(e) => return err(e),
    };
    // A brand-new account needs its initial key for the native-token
    // program to name it. The caller may pass it; otherwise, when the
    // registrar is an app-wallet account, the wallet itself supplies
    // it (a public key state, no secret crosses to the faucet). A
    // Wallez registrar exposes no initial key through WallezKit, so
    // that path still claims by account id alone and the faucet
    // refuses plainly if the account has never received funds.
    let initial_key = str_arg(args, "initial_key")
        .filter(|key| !key.trim().is_empty())
        .or_else(|| {
            app_wallet_initial_key(
                &wallet_dir(args),
                &wallet_password(args),
                &wallet_sequencer_url(args),
                account,
            )
        });
    let result = block_on(async {
        let mut body = json!({ "account": account.to_string() });
        if let Some(key) = initial_key {
            body["initial_key"] = json!(key);
        }
        let resp = reqwest::Client::new()
            .post(format!("{base}/claim"))
            .timeout(Duration::from_secs(120))
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("faucet did not answer: {e}"))?;
        let status = resp.status();
        let v = resp
            .json::<Value>()
            .await
            .map_err(|e| format!("faucet sent an unreadable reply: {e}"))?;
        if status.is_success() {
            Ok(v)
        } else {
            Err(v
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("The faucet refused the claim.")
                .to_string())
        }
    });
    match result {
        Ok(v) => ok(v),
        Err(e) => err(e),
    }
}

/// The app wallet's initial key for `account`, when the wallet on
/// this device holds that account. `None` when there is no app
/// wallet, it cannot be opened, or the account is not in it (the
/// Wallez and pasted-registrar paths): the claim then goes by
/// account id alone, exactly as before.
fn app_wallet_initial_key(
    dir: &std::path::Path,
    pw: &str,
    seq_url: &str,
    account: lee_core::account::AccountId,
) -> Option<String> {
    if !wallet_present(dir) {
        return None;
    }
    let wallet = open_wallet(dir, pw, seq_url).ok()?;
    wallet
        .get_account_initial_key(account)
        .map(|key| key.to_string())
}

/// Sign + submit a registration tx in-app using the app wallet at
/// ~/.logos-osm/wallet/. Runs as a background job (wallet sync + submit +
/// poll take minutes): returns {job_id} immediately; poll job_status for
/// the result. The wallet must already exist (Use app wallet creates it).
fn op_sign_tx(args: &Value) -> *mut c_char {
    // Embedded-wallet fallback for every anchoring shape: one region
    // (`region`), a batch (`regions`, comma-separated, one batch tx), or
    // registry Init (`kind: "init"`). When Wallez is connected the app
    // proposes the same built tx through proposePubTx instead.
    let kind = str_arg(args, "kind").unwrap_or_default();
    let regions: Vec<String> = if let Some(spec) = str_arg(args, "regions") {
        spec.split(',')
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(String::from)
            .collect()
    } else if let Some(region) = str_arg(args, "region") {
        vec![region]
    } else {
        Vec::new()
    };
    if kind != "init" && regions.is_empty() {
        return err("Choose a region to anchor first.");
    }
    let Some(reg_hex) = str_arg(args, "registrar_hex").or_else(|| str_arg(args, "owner_hex"))
    else {
        return err(
            "Connect Wallez, use the app wallet, or set a registrar account first, then anchor.",
        );
    };
    let registrar = match parse_account(&reg_hex) {
        Ok(a) => a,
        Err(e) => return err(format!("registrar_hex: {e}")),
    };
    let Some(st) = state_snapshot(args) else {
        return err("osm not open: call open first");
    };
    let program_account = match require_program_account(&st) {
        Ok(a) => a,
        Err(_) => {
            return err(
                "The registry program is not configured in this app build yet, so anchoring cannot start.",
            )
        }
    };
    let (built, region_label) = if kind == "init" {
        (
            build_init(&program_account, &registrar),
            "registry init".to_string(),
        )
    } else {
        let catalog = client(&st).catalog();
        let mut regs = Vec::with_capacity(regions.len());
        for region in &regions {
            let rec = match catalog.iter().find(|c| &c.region == region) {
                Some(r) => r,
                None => {
                    return err(format!(
                        "{region} is not in the local catalog (host it first)"
                    ))
                }
            };
            let cid = match &rec.cid {
                Some(c) => c.clone(),
                None => return err(format!("catalog record for {region} has no cid")),
            };
            let snap = crate::HostedSnapshot {
                region: rec.region.clone(),
                cid,
                checksum: rec.md5,
                version: rec.version,
                bytes: 0,
                path: rec.path.clone(),
            };
            regs.push(snap.registration(None));
        }
        if regs.len() == 1 {
            (
                build_register_region(&program_account, &registrar, &regs[0]),
                regions[0].clone(),
            )
        } else {
            if regs.len() > crate::registry::MAX_BATCH {
                return err(format!(
                    "batch registration takes at most {} regions, got {}",
                    crate::registry::MAX_BATCH,
                    regs.len()
                ));
            }
            (
                build_register_regions_batch(&program_account, &registrar, &regs),
                regions.join(","),
            )
        }
    };
    let region = region_label;
    let seq_url = st.sequencer_url.clone();
    let wallet_dir = str_arg(args, "wallet_dir").map(PathBuf::from);
    let pw = wallet_password(args);
    let label = format!("sign {} on-chain", region);
    let job_id = match spawn_wallet_job("sign_tx", label, move |_partial| {
        let dir = wallet_dir.unwrap_or_else(|| home_dir_path().join(".logos-osm").join("wallet"));
        let config_path = dir.join("config.json");
        let storage_path = dir.join("storage");
        if !config_path.exists() && !storage_path.exists() {
            return Err(
                "No app wallet on this device yet. Use Use app wallet to generate or import one, then anchor again."
                    .to_string(),
            );
        }
        restrict_wallet_dir(&dir);
        let overrides = WalletConfigOverrides {
            sequencer: Some(SequencerConnectionData {
                sequencer_addr: seq_url.parse().map_err(|e| format!("sequencer url: {e}"))?,
                basic_auth: None,
            }),
            seq_tx_poll_max_blocks: Some(200),
            seq_poll_max_retries: Some(2000),
            seq_poll_timeout: Some(Duration::from_secs(3)),
            ..Default::default()
        };
        let mut wallet =
            WalletCore::new_update_chain(config_path, storage_path, Some(overrides), &pw)
                .map_err(|e| format!("Could not open the app wallet on this device ({e:#}). Use Use app wallet to check it, then anchor again."))?;
        rt().block_on(async move {
            wallet
                .sync_to_latest_block()
                .await
                .map_err(|e| format!("The app wallet could not sync with the testnet ({e:#}). Check your connection, then anchor again."))?;
            let mentions = built.mentions();
            let h = wallet
                .send_pub_tx(mentions, built.root, built.instruction.clone())
                .await
                .map_err(|e| format!("Submitting the registration failed ({e:?}). Nothing was anchored; try again."))?;
            // Poll for inclusion (up to 120 s).
            for _ in 0..60 {
                if wallet.poll_transaction(h).await.is_ok() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            wallet
                .sync_to_latest_block()
                .await
                .map_err(|e| format!("The registration was submitted, but the wallet could not sync afterwards ({e:#}). Re-check the region status in a minute."))?;
            Ok(json!({
                "tx_hash": format!("{:?}", h),
                "region": region,
                "registrar_hex": hex::encode(registrar.value()),
                "included": true
            }))
        })
    }) {
        Ok(id) => id,
        Err(e) => return err(e),
    };
    ok(json!({ "job_id": job_id }))
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// Resolve the user's home directory. `HOME` is set on Unix; on Windows it is
/// usually unset, so fall back to `USERPROFILE` before giving up (an empty
/// path, which the caller joins relative paths onto).
fn home_dir_path() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Where the wallet lives (default ~/.logos-osm/wallet/). Override via
/// the `wallet_dir` arg.
fn wallet_dir(args: &Value) -> PathBuf {
    str_arg(args, "wallet_dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir_path().join(".logos-osm").join("wallet"))
}

/// The app wallet is a testnet convenience wallet: its storage is sealed
/// under this built-in password (upstream seals with AES-GCM/Argon2id
/// whenever the password is non-empty), not a password the user chose.
/// The popup says so plainly. A real user password (prompt on create,
/// unlock on open, change-password flow) is a follow-up; until then the
/// wallet directory is restricted to the owner (0700) and the recovery
/// phrase is the only way back in if the files are lost. Do not put
/// anything of real value in this wallet.
const DEFAULT_WALLET_PASSWORD: &str = "testpw";
const PRIMARY_LABEL: &str = "primary";
const DEFAULT_SEQUENCER_URL: &str = "https://testnet.lez.logos.co";

fn wallet_password(args: &Value) -> String {
    str_arg(args, "wallet_password").unwrap_or_else(|| DEFAULT_WALLET_PASSWORD.to_string())
}

/// Sequencer URL for wallet ops: the opened session's, else the testnet
/// default. Status is a local read (constructing the client does not
/// connect), so it must not dead-end just because no session is open.
fn wallet_sequencer_url(args: &Value) -> String {
    state_snapshot(args)
        .map(|st| st.sequencer_url)
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SEQUENCER_URL.to_string())
}

fn wallet_overrides(seq_url: &str) -> Result<WalletConfigOverrides, String> {
    Ok(WalletConfigOverrides {
        sequencer: Some(SequencerConnectionData {
            sequencer_addr: seq_url
                .parse()
                .map_err(|_| "The testnet endpoint in settings is not a valid URL.".to_string())?,
            basic_auth: None,
        }),
        seq_tx_poll_max_blocks: Some(200),
        seq_poll_max_retries: Some(2000),
        seq_poll_timeout: Some(Duration::from_secs(3)),
        // Small sync batches: sequencer responses cap at 10 MiB and
        // larger batches fail with "Response is too big".
        seq_block_poll_max_amount: Some(5),
        ..Default::default()
    })
}

/// Restrict the wallet directory to its owner (0700 on Unix). Best
/// effort: a filesystem that refuses chmod must not brick the wallet.
fn restrict_wallet_dir(dir: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = dir;
}

fn ensure_wallet_dir(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| {
        format!(
            "Could not create the app wallet folder at {} ({e}). Check that the folder is writable, then try again.",
            dir.display()
        )
    })?;
    restrict_wallet_dir(dir);
    Ok(())
}

fn wallet_present(dir: &std::path::Path) -> bool {
    dir.join("config.json").exists() || dir.join("storage").exists()
}

type WalletCoreT = WalletCore<sequencer_service_rpc::SequencerClient>;

/// Open the existing wallet properly, through the same password path
/// signing uses. The storage file is sealed (AES-GCM/Argon2id under the
/// built-in password), so it cannot be read as plaintext JSON — the old
/// status op did exactly that, never found the primary account, and
/// dead-ended every "Show my wallet" against a healthy wallet.
fn open_wallet(dir: &std::path::Path, pw: &str, seq_url: &str) -> Result<WalletCoreT, String> {
    let overrides = wallet_overrides(seq_url)?;
    WalletCore::new_update_chain(
        dir.join("config.json"),
        dir.join("storage"),
        Some(overrides),
        pw,
    )
    .map_err(|e| {
        format!(
            "Could not open the app wallet on this device ({e:#}). Import your recovery phrase to restore it; importing backs up the current wallet first."
        )
    })
}

fn primary_account(wallet: &WalletCoreT) -> Option<lee_core::account::AccountId> {
    use wallet::account::{AccountIdWithPrivacy, Label};
    match wallet.storage().resolve_label(&Label::new(PRIMARY_LABEL)) {
        Some(AccountIdWithPrivacy::Public(id)) => Some(id),
        _ => None,
    }
}

/// The wallet's public accounts (the ones that can be a registrar),
/// with their labels, for the finish-setup state.
fn wallet_accounts_json(wallet: &WalletCoreT) -> Vec<Value> {
    use wallet::account::AccountIdWithPrivacy;
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (id, _chain_index) in wallet.storage().key_chain().public_account_ids() {
        let hex = hex::encode(id.value());
        if !seen.insert(hex.clone()) {
            continue;
        }
        let labels: Vec<String> = wallet
            .storage()
            .labels_for_account(AccountIdWithPrivacy::Public(id))
            .map(|l| l.to_string())
            .collect();
        out.push(json!({
            "account_id_hex": hex,
            "account_id_b58": id.to_string(),
            "labels": labels,
        }));
    }
    out
}

/// Status value for the popup: absent, present with a primary account,
/// or present but setup unfinished (`needs_primary`, with the accounts
/// that do exist) — never an error just because the primary account is
/// missing. An error means the wallet files could not be opened at all.
fn wallet_status_value(dir: &std::path::Path, pw: &str, seq_url: &str) -> Result<Value, String> {
    if !wallet_present(dir) {
        return Ok(json!({
            "present": false,
            "needs_primary": false,
            "accounts": [],
            "wallet_dir": dir.display().to_string(),
        }));
    }
    restrict_wallet_dir(dir);
    let wallet = open_wallet(dir, pw, seq_url)?;
    let primary = primary_account(&wallet);
    Ok(json!({
        "present": true,
        "needs_primary": primary.is_none(),
        "account_id_hex": primary.map(|id| hex::encode(id.value())),
        "account_id_b58": primary.map(|id| id.to_string()),
        "accounts": wallet_accounts_json(&wallet),
        "last_synced_block": wallet.storage().last_synced_block(),
        "wallet_dir": dir.display().to_string(),
    }))
}

/// Check the app wallet and return its primary account, or the
/// finish-setup state when the wallet exists without one.
fn op_wallet_status(args: &Value) -> *mut c_char {
    let dir = wallet_dir(args);
    let pw = wallet_password(args);
    let seq_url = wallet_sequencer_url(args);
    match wallet_status_value(&dir, &pw, &seq_url) {
        Ok(v) => ok(v),
        Err(e) => err(e),
    }
}

/// How hard the post-create sync tries before reporting `sync: failed`.
/// The account and mnemonic are already saved and shown by then, so a
/// failed sync is a field in the result, never a lost wallet.
struct SyncPolicy {
    attempts: u32,
    backoff: Duration,
}

impl SyncPolicy {
    fn production() -> Self {
        // The testnet endpoint 502s in bursts; retry transient failures
        // (10s backoff, up to 12 attempts) before giving up.
        Self {
            attempts: 12,
            backoff: Duration::from_secs(10),
        }
    }
    #[cfg(test)]
    fn fast_fail() -> Self {
        Self {
            attempts: 1,
            backoff: Duration::ZERO,
        }
    }
}

async fn sync_wallet_best_effort(
    wallet: &mut WalletCoreT,
    policy: &SyncPolicy,
) -> (&'static str, Option<String>) {
    let mut attempt = 0;
    loop {
        attempt += 1;
        match wallet.sync_to_latest_block().await {
            Ok(_) => return ("synced", None),
            Err(e) => {
                let m = e.to_string();
                let transient = m.contains("502")
                    || m.contains("timed out")
                    || m.contains("connection closed")
                    || m.contains("connection refused");
                if transient && attempt < policy.attempts.max(1) {
                    tokio::time::sleep(policy.backoff).await;
                    continue;
                }
                return ("failed", Some(format!("{e:#}")));
            }
        }
    }
}

struct WalletAccountOutcome {
    account_id: lee_core::account::AccountId,
    created_primary: bool,
    sync_status: &'static str,
    sync_error: Option<String>,
    last_synced_block: u64,
}

/// Create (or select the existing) primary account on an opened wallet,
/// publish it through `before_sync` the moment it is saved on disk,
/// then sync best-effort. Account creation itself needs no network;
/// only the sync does, and its failure is reported in the outcome
/// instead of failing the job and losing the mnemonic.
async fn wallet_account_or_err(
    wallet: &mut WalletCoreT,
    label: &str,
    policy: &SyncPolicy,
    before_sync: impl FnOnce(lee_core::account::AccountId, bool),
) -> Result<WalletAccountOutcome, String> {
    use wallet::account::{AccountIdWithPrivacy, Label};
    use wallet::cli::{
        account::{AccountSubcommand, NewSubcommand},
        Command, SubcommandReturnValue,
    };
    match wallet.storage().resolve_label(&Label::new(label)) {
        Some(AccountIdWithPrivacy::Public(account_id)) => {
            before_sync(account_id, false);
            return Ok(WalletAccountOutcome {
                account_id,
                created_primary: false,
                sync_status: "pending",
                sync_error: None,
                last_synced_block: wallet.storage().last_synced_block(),
            });
        }
        Some(AccountIdWithPrivacy::Private(_)) => {
            return Err(format!(
                "This wallet's '{label}' account is a private account, so it cannot be the registrar. Import your recovery phrase to rebuild the wallet; importing backs up the current wallet first."
            ));
        }
        None => {}
    }
    let result = wallet::cli::execute_subcommand(
        wallet,
        Command::Account(AccountSubcommand::New(NewSubcommand::Public {
            cci: None,
            label: Some(label.to_string().into()),
        })),
    )
    .await
    .map_err(|e| {
        format!(
            "The wallet was saved on this device, but its primary account could not be created ({e:#}). Open Use app wallet and choose Finish wallet setup to try again."
        )
    })?;
    let SubcommandReturnValue::RegisterAccount { account_id } = result else {
        return Err(
            "The wallet was saved on this device, but its primary account could not be created. Open Use app wallet and choose Finish wallet setup to try again."
                .to_string(),
        );
    };
    // The account is persisted by the create handler; publish it (and,
    // for create, the mnemonic riding in the partial result) before
    // the sync, which may take minutes or fail outright.
    before_sync(account_id, true);
    let (sync_status, sync_error) = sync_wallet_best_effort(wallet, policy).await;
    Ok(WalletAccountOutcome {
        account_id,
        created_primary: true,
        sync_status,
        sync_error,
        last_synced_block: wallet.storage().last_synced_block(),
    })
}

fn set_partial(cell: &PartialCell, value: Value) {
    if let Ok(mut guard) = cell.lock() {
        *guard = Some(value);
    }
}

/// Result JSON shared by create/import/finish-setup, in its early
/// (sync pending) and final (sync synced/failed) forms.
fn wallet_result_json(
    base: Value,
    account_id: Option<lee_core::account::AccountId>,
    sync_status: &str,
    sync_error: Option<&str>,
    last_synced_block: Option<u64>,
) -> Value {
    let mut v = base;
    if let Value::Object(ref mut map) = v {
        map.insert(
            "account_id_hex".into(),
            json!(account_id.map(|id| hex::encode(id.value()))),
        );
        map.insert(
            "account_id_b58".into(),
            json!(account_id.map(|id| id.to_string())),
        );
        map.insert("sync".into(), json!(sync_status));
        map.insert("sync_error".into(), json!(sync_error));
        map.insert("last_synced_block".into(), json!(last_synced_block));
    }
    v
}

fn create_wallet_at(
    dir: &std::path::Path,
    pw: &str,
    seq_url: &str,
    policy: &SyncPolicy,
    partial: &PartialCell,
) -> Result<Value, String> {
    if dir.join("storage").exists() {
        return Err(
            "An app wallet already exists on this device. Use Show my wallet to see its account, or import a recovery phrase to replace it (the current wallet is backed up first)."
                .to_string(),
        );
    }
    ensure_wallet_dir(dir)?;
    let overrides = wallet_overrides(seq_url)?;
    let (mut wallet, mnemonic) = WalletCore::new_init_storage(
        dir.join("config.json"),
        dir.join("storage"),
        Some(overrides),
        pw,
    )
    .map_err(|e| format!("Could not create the app wallet ({e:#}). Try again."))?;
    // Persist immediately: from here the wallet exists on disk even if
    // account creation or the sync fails, and finish-setup can complete
    // it later instead of dead-ending on "already exists".
    wallet.store_persistent_data().map_err(|e| {
        format!("Could not save the new app wallet on this device ({e:#}). Check that the wallet folder is writable, then try again.")
    })?;
    restrict_wallet_dir(dir);
    let base = json!({
        "created": true,
        "mnemonic": mnemonic.to_string(),
        "wallet_dir": dir.display().to_string(),
    });
    // Publish the mnemonic before account creation and sync: it is the
    // only copy, and no later failure may take it with it.
    set_partial(
        partial,
        wallet_result_json(base.clone(), None, "pending", None, None),
    );
    let partial2 = partial.clone();
    let base2 = base.clone();
    let outcome = rt().block_on(wallet_account_or_err(
        &mut wallet,
        PRIMARY_LABEL,
        policy,
        move |account_id, _created| {
            set_partial(
                &partial2,
                wallet_result_json(base2, Some(account_id), "pending", None, None),
            );
        },
    ))?;
    Ok(wallet_result_json(
        base,
        Some(outcome.account_id),
        outcome.sync_status,
        outcome.sync_error.as_deref(),
        Some(outcome.last_synced_block),
    ))
}

/// Generate a fresh app wallet: new keypair, new primary account, and a
/// recovery mnemonic shown once. Runs as a job; the mnemonic and
/// account are published as the job's partial result before the
/// testnet sync, so a sync failure cannot lose them.
fn op_wallet_create(args: &Value) -> *mut c_char {
    let dir = wallet_dir(args);
    if dir.join("storage").exists() {
        return err(
            "An app wallet already exists on this device. Use Show my wallet to see its account, or import a recovery phrase to replace it (the current wallet is backed up first).",
        );
    }
    let pw = wallet_password(args);
    let seq_url = wallet_sequencer_url(args);
    match spawn_wallet_job(
        "wallet_create",
        "generate app wallet".to_string(),
        move |partial| create_wallet_at(&dir, &pw, &seq_url, &SyncPolicy::production(), &partial),
    ) {
        Ok(job_id) => ok(json!({ "job_id": job_id, "op": "wallet_create" })),
        Err(e) => err(e),
    }
}

/// Where an import moves the previous wallet: a timestamped sibling
/// directory. Refuses layouts where the move could take out more than
/// the wallet (filesystem root, the home directory itself).
fn wallet_backup_candidate(dir: &std::path::Path) -> Result<PathBuf, String> {
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| {
            "The app wallet folder is not a folder that can be backed up safely.".to_string()
        })?;
    let parent = dir.parent().ok_or_else(|| {
        "The app wallet folder is not a folder that can be backed up safely.".to_string()
    })?;
    let home = home_dir_path();
    if !home.as_os_str().is_empty() {
        let canon =
            |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if canon(dir) == canon(&home) {
            return Err(
                "The app wallet folder is not a folder that can be backed up safely.".to_string(),
            );
        }
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut candidate = parent.join(format!("{name}.backup-{secs}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = parent.join(format!("{name}.backup-{secs}-{n}"));
        n += 1;
    }
    Ok(candidate)
}

/// Move the whole existing wallet directory aside before an import.
/// Moving the directory (not deleting selected files) keeps config,
/// sealed storage and the spent-nullifier cache consistent with each
/// other in the backup, and leaves the new wallet with a fresh
/// nullifier cache instead of the old wallet's.
fn backup_existing_wallet(dir: &std::path::Path) -> Result<Option<PathBuf>, String> {
    if !dir.exists() {
        return Ok(None);
    }
    if !dir.is_dir() {
        return Err(format!(
            "The app wallet path at {} is not a folder, so it cannot be backed up or replaced safely.",
            dir.display()
        ));
    }
    let mut entries = std::fs::read_dir(dir).map_err(|e| {
        format!(
            "Could not read the current app wallet folder at {} ({e}), so importing stopped before changing anything.",
            dir.display()
        )
    })?;
    if entries.next().is_none() {
        return Ok(None);
    }
    let candidate = wallet_backup_candidate(dir)?;
    std::fs::rename(dir, &candidate).map_err(|e| {
        format!(
            "Could not back up the current app wallet to {} ({e}), so importing stopped before changing anything.",
            candidate.display()
        )
    })?;
    restrict_wallet_dir(&candidate);
    Ok(Some(candidate))
}

fn import_wallet_inner(
    dir: &std::path::Path,
    parsed: &bip39::Mnemonic,
    pw: &str,
    seq_url: &str,
    policy: &SyncPolicy,
    partial: &PartialCell,
    backup_dir: Option<&std::path::Path>,
) -> Result<Value, String> {
    ensure_wallet_dir(dir)?;
    let overrides = wallet_overrides(seq_url)?;
    // new_init_storage creates a fresh seed; restore_storage rebuilds
    // from the imported mnemonic in place.
    let (mut wallet, _new_mnemonic) = WalletCore::new_init_storage(
        dir.join("config.json"),
        dir.join("storage"),
        Some(overrides),
        pw,
    )
    .map_err(|e| format!("Could not start the imported wallet ({e:#}). Try again."))?;
    wallet.restore_storage(parsed);
    wallet.store_persistent_data().map_err(|e| {
        format!("Could not save the imported wallet on this device ({e:#}). Check that the wallet folder is writable, then try again.")
    })?;
    restrict_wallet_dir(dir);
    let base = json!({
        "imported": true,
        "backup_dir": backup_dir.map(|p| p.display().to_string()),
        "wallet_dir": dir.display().to_string(),
    });
    set_partial(
        partial,
        wallet_result_json(base.clone(), None, "pending", None, None),
    );
    let partial2 = partial.clone();
    let base2 = base.clone();
    let outcome = rt().block_on(wallet_account_or_err(
        &mut wallet,
        PRIMARY_LABEL,
        policy,
        move |account_id, _created| {
            set_partial(
                &partial2,
                wallet_result_json(base2, Some(account_id), "pending", None, None),
            );
        },
    ))?;
    Ok(wallet_result_json(
        base,
        Some(outcome.account_id),
        outcome.sync_status,
        outcome.sync_error.as_deref(),
        Some(outcome.last_synced_block),
    ))
}

fn import_wallet_at(
    dir: &std::path::Path,
    parsed: &bip39::Mnemonic,
    pw: &str,
    seq_url: &str,
    policy: &SyncPolicy,
    partial: &PartialCell,
) -> Result<Value, String> {
    let backup = backup_existing_wallet(dir)?;
    match import_wallet_inner(dir, parsed, pw, seq_url, policy, partial, backup.as_deref()) {
        Ok(v) => Ok(v),
        Err(e) => match &backup {
            Some(b) => Err(format!(
                "{e} Your previous wallet is backed up at {}.",
                b.display()
            )),
            None => Err(e),
        },
    }
}

/// Import a wallet from a recovery phrase. The previous wallet is
/// moved to a timestamped backup folder first, never deleted. Runs as
/// a job; the account is published before the sync, as with create.
fn op_wallet_import(args: &Value) -> *mut c_char {
    let Some(mnemonic) = str_arg(args, "mnemonic") else {
        return err("Paste your recovery phrase first, then import.");
    };
    // Validate before touching the existing wallet.
    let parsed = match bip39::Mnemonic::parse(mnemonic.trim()) {
        Ok(m) => m,
        Err(_) => return err(
            "That recovery phrase is not valid. Check the words and their order, then try again.",
        ),
    };
    let dir = wallet_dir(args);
    let pw = wallet_password(args);
    let seq_url = wallet_sequencer_url(args);
    match spawn_wallet_job(
        "wallet_import",
        "import app wallet".to_string(),
        move |partial| {
            import_wallet_at(
                &dir,
                &parsed,
                &pw,
                &seq_url,
                &SyncPolicy::production(),
                &partial,
            )
        },
    ) {
        Ok(job_id) => ok(json!({ "job_id": job_id, "op": "wallet_import" })),
        Err(e) => err(e),
    }
}

fn ensure_primary_at(
    dir: &std::path::Path,
    pw: &str,
    seq_url: &str,
    policy: &SyncPolicy,
    partial: &PartialCell,
) -> Result<Value, String> {
    if !wallet_present(dir) {
        return Err(
            "No app wallet on this device yet. Generate a new one or import a recovery phrase first."
                .to_string(),
        );
    }
    restrict_wallet_dir(dir);
    let mut wallet = open_wallet(dir, pw, seq_url)?;
    let base = json!({
        "ensured": true,
        "wallet_dir": dir.display().to_string(),
    });
    let partial2 = partial.clone();
    let base2 = base.clone();
    let outcome = rt().block_on(wallet_account_or_err(
        &mut wallet,
        PRIMARY_LABEL,
        policy,
        move |account_id, created| {
            let mut v = wallet_result_json(base2, Some(account_id), "pending", None, None);
            if let Value::Object(ref mut map) = v {
                map.insert("created_primary".into(), json!(created));
            }
            set_partial(&partial2, v);
        },
    ))?;
    let mut v = wallet_result_json(
        base,
        Some(outcome.account_id),
        outcome.sync_status,
        outcome.sync_error.as_deref(),
        Some(outcome.last_synced_block),
    );
    if let Value::Object(ref mut map) = v {
        map.insert("created_primary".into(), json!(outcome.created_primary));
    }
    Ok(v)
}

/// Finish setup on an existing wallet that has no primary account:
/// create/select it on the opened wallet. Runs as a job, like create.
fn op_wallet_ensure_primary(args: &Value) -> *mut c_char {
    let dir = wallet_dir(args);
    if !wallet_present(&dir) {
        return err(
            "No app wallet on this device yet. Generate a new one or import a recovery phrase first.",
        );
    }
    let pw = wallet_password(args);
    let seq_url = wallet_sequencer_url(args);
    match spawn_wallet_job(
        "wallet_ensure_primary",
        "finish wallet setup".to_string(),
        move |partial| ensure_primary_at(&dir, &pw, &seq_url, &SyncPolicy::production(), &partial),
    ) {
        Ok(job_id) => ok(json!({ "job_id": job_id, "op": "wallet_ensure_primary" })),
        Err(e) => err(e),
    }
}

fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(|v| v.as_str()).map(String::from)
}

#[cfg(test)]
mod tests {
    //! Exercises the C ABI directly. Network ops (host/fetch/discover/update)
    //! need live Geofabrik/Storage and are covered by the CLI + live tests;
    //! here we verify dispatch, state persistence, tx JSON, and error paths.
    use super::*;
    use std::ffi::CString;

    fn invoke(name: &str, args: &serde_json::Value) -> Value {
        let n = CString::new(name).unwrap();
        let a = CString::new(args.to_string()).unwrap();
        // SAFETY: both pointers are valid null-terminated UTF-8 CStrings.
        let ptr = unsafe { logos_osm_invoke(n.as_ptr(), a.as_ptr()) };
        let s = unsafe { CString::from_raw(ptr) }
            .to_string_lossy()
            .to_string();
        serde_json::from_str(&s).unwrap_or(Value::Null)
    }

    fn invoke_no_args(name: &str) -> Value {
        let n = CString::new(name).unwrap();
        // SAFETY: `n` is a valid CString; args is null (empty object).
        let ptr = unsafe { logos_osm_invoke(n.as_ptr(), std::ptr::null()) };
        let s = unsafe { CString::from_raw(ptr) }
            .to_string_lossy()
            .to_string();
        serde_json::from_str(&s).unwrap_or(Value::Null)
    }

    /// The program account the tests configure (hex, 32 bytes).
    const PROGRAM_ACCOUNT_HEX: &str =
        "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

    fn fresh_state() -> (String, String) {
        let dir = tempfile::tempdir().unwrap();
        let nano = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_string();
        let base = dir.keep();
        (
            format!("{}/osm-ffi-{nano}.json", base.display()),
            format!("{}/cache-{nano}", base.display()),
        )
    }

    #[test]
    fn ffi_op_dispatch_and_persistence() {
        let (state, cache) = fresh_state();
        // A named session of this test's own: the default session is
        // process-global, and parallel tests opening theirs made the
        // before-open status check race (deterministic on macOS).
        let session = format!("dispatch-test-{state}");
        // Before open: status reports not open.
        let r = invoke("status", &json!({ "session": session }));
        assert!(!r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
        // Open (in-memory storage; offline).
        let r = invoke(
            "open",
            &json!({
                "state_path": state,
                "cache_dir": cache,
                "memory": true,
                // The address a deployment would have returned.
                "program_account_hex": PROGRAM_ACCOUNT_HEX,
                "session": session,
            }),
        );
        assert!(
            r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "{r}"
        );
        // status reflects the config.
        let r = invoke("status", &json!({ "session": session }));
        assert_eq!(r["result"]["memory_storage"].as_bool(), Some(true));
        assert_eq!(r["result"]["catalog"].as_u64(), Some(0));
        // regions: full set + parent filter.
        let r = invoke_no_args("regions");
        assert_eq!(r["result"]["count"].as_u64(), Some(REGIONS.len() as u64));
        let r = invoke("regions", &json!({ "parent": "us" }));
        assert_eq!(r["result"]["count"].as_u64(), Some(8));
        // catalog empty.
        let r = invoke("catalog", &json!({ "session": session }));
        assert!(r["result"].as_array().unwrap().is_empty());
        // register without catalog -> error naming the region.
        let r = invoke(
            "register",
            &json!({ "region": "germany", "registrar_hex": "09".repeat(32), "session": session }),
        );
        assert!(!r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
        assert!(r["error"].as_str().unwrap().contains("germany"));
        // init builds a tx against the pinned program id.
        let r = invoke(
            "init",
            &json!({ "owner_hex": "07".repeat(32), "session": session }),
        );
        assert!(
            r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "{r}"
        );
        assert_eq!(
            r["result"]["program_account_hex"].as_str().unwrap(),
            PROGRAM_ACCOUNT_HEX
        );
        assert_eq!(r["result"]["encoding"].as_str().unwrap(), "borsh");
        // The instruction is borsh bytes now; decode them back (the guest's
        // exact decode path) and check they name the owner we passed.
        let words = hex::decode(r["result"]["instruction_hex"].as_str().unwrap()).unwrap();
        let back: crate::registry::Instruction = borsh::from_slice(&words).unwrap();
        assert_eq!(
            back,
            crate::registry::Instruction::Init { owner: [0x07; 32] }
        );
        // bad program id rejected at open.
        let r = invoke(
            "open",
            &json!({ "state_path": state, "program_account_hex": "zz", "session": session }),
        );
        assert!(!r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
        // unknown op.
        let r = invoke_no_args("nope");
        assert!(!r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
    }

    #[test]
    fn faucet_url_defaults_to_hosted_and_clear_disables() {
        let (state, cache) = fresh_state();
        let r = invoke(
            "open",
            &json!({ "state_path": state, "cache_dir": cache, "memory": true,
                     "session": "faucet-default-test" }),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["result"]["faucet_url"], DEFAULT_FAUCET_URL);
        // Explicit clear in advanced settings disables the faucet and
        // persists across reopen (no default resurrection).
        let r = invoke(
            "open",
            &json!({ "state_path": state, "cache_dir": cache, "memory": true,
                     "faucet_url": "", "session": "faucet-default-test" }),
        );
        assert_eq!(r["result"]["faucet_url"], "");
        let r = invoke(
            "open",
            &json!({ "state_path": state, "cache_dir": cache, "memory": true,
                     "session": "faucet-default-test" }),
        );
        assert_eq!(r["result"]["faucet_url"], "");
    }

    #[test]
    fn program_account_round_trip() {
        // The configured program account parses back to the same 32 bytes.
        let hex_id = "0f".repeat(32);
        let a = parse_account(&hex_id).unwrap();
        assert_eq!(hex::encode(a.value()), hex_id);
        // The base58 Display form a wallet shows parses back to the same account.
        let b = parse_account(&a.to_string()).unwrap();
        assert_eq!(a.value(), b.value());
        assert!(parse_account("0123").is_err());
    }

    #[test]
    fn ffi_tx_json_carries_wallez_envelope_and_config() {
        // Headless anchoring journey: open with faucet/public-storage
        // config, build Init, and check the exact envelope QML passes to
        // proposePubTx (mentions, calldata, root, payer, description).
        let (state, cache) = fresh_state();
        let r = invoke(
            "open",
            &json!({
                "state_path": state, "cache_dir": cache, "memory": true,
                "program_account_hex": PROGRAM_ACCOUNT_HEX,
                "public_storage_url": "https://public.example",
                "faucet_url": "https://faucet.example",
                "session": "wallez-test",
            }),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert_eq!(r["result"]["public_storage_url"], "https://public.example");
        assert_eq!(r["result"]["faucet_url"], "https://faucet.example");
        // Empty storage_url is auto-detect mode, not a dead endpoint.
        assert_eq!(r["result"]["storage_url"], "");

        let owner_hex = "07".repeat(32);
        let r = invoke(
            "init",
            &json!({ "owner_hex": owner_hex, "session": "wallez-test" }),
        );
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        let wallez = &r["result"]["wallez"];
        assert_eq!(wallez["root_index"], 0);
        assert_eq!(wallez["calldata_hex"], r["result"]["instruction_hex"]);
        assert_eq!(
            wallez["description"],
            "Initialize the OpenStreetMap registry"
        );
        let mentions = wallez["mentions"].as_array().unwrap();
        assert_eq!(mentions.len(), 2);
        assert_eq!(mentions[0]["kind"], "public_pda");
        assert_eq!(
            mentions[0]["seed_hex"],
            hex::encode(crate::registry::REGISTRY_SEED)
        );
        assert_eq!(mentions[1]["kind"], "public");
        assert_eq!(mentions[1]["authorizes"], true);
        assert_eq!(wallez["payer_id"], mentions[1]["account_id"]);
        // Payer parses back to the owner account.
        let payer = parse_account(wallez["payer_id"].as_str().unwrap()).unwrap();
        assert_eq!(hex::encode(payer.value()), owner_hex);

        // Faucet claim without a registrar account fails plainly, before
        // any network call.
        let r = invoke("faucet_claim", &json!({ "session": "wallez-test" }));
        assert!(!r["ok"].as_bool().unwrap(), "{r}");
        assert!(r["error"].as_str().unwrap().contains("registrar"), "{r}");

        // A fresh install defaults reads to the verified public
        // endpoint; clearing it in advanced settings sticks.
        let (state2, cache2) = fresh_state();
        let r = invoke(
            "open",
            &json!({
                "state_path": state2, "cache_dir": cache2, "memory": true,
                "program_account_hex": PROGRAM_ACCOUNT_HEX,
                "session": "wallez-defaults",
            }),
        );
        assert_eq!(
            r["result"]["public_storage_url"],
            crate::storage::DEFAULT_PUBLIC_STORAGE_URL
        );
        let r = invoke(
            "open",
            &json!({
                "state_path": state2, "cache_dir": cache2, "memory": true,
                "program_account_hex": PROGRAM_ACCOUNT_HEX,
                "public_storage_url": "",
                "session": "wallez-defaults",
            }),
        );
        assert_eq!(r["result"]["public_storage_url"], "");

        // Storage status in memory mode is a plain sentence.
        let r = invoke("storage_status", &json!({ "session": "wallez-test" }));
        assert!(r["ok"].as_bool().unwrap(), "{r}");
        assert!(r["result"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Storage: "));
    }

    /// `lookup_bulk` against an unreachable sequencer: the op still succeeds
    /// (a partial answer beats none — the `sizes` contract), every region
    /// carries its own error, the dispatch tags the result with the op name,
    /// and the statuses MERGE into the cached state (a subset fetch keeps the
    /// earlier entries). Runs on its own session so the parallel default-
    /// session test cannot race it.
    #[test]
    fn ffi_lookup_bulk_shape_and_state_cache() {
        let (state, cache) = fresh_state();
        // Before open: the not-open error.
        let r = invoke(
            "lookup_bulk",
            &json!({ "regions": "germany,france", "session": "bulk-test" }),
        );
        assert!(!r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
        // Open with no program account recorded -> the op names what to set.
        let r = invoke(
            "open",
            &json!({
                "state_path": state, "cache_dir": cache, "memory": true,
                "session": "bulk-test",
            }),
        );
        assert!(
            r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "{r}"
        );
        let r = invoke(
            "lookup_bulk",
            &json!({ "regions": "germany", "session": "bulk-test" }),
        );
        assert!(!r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
        assert!(
            r["error"].as_str().unwrap().contains("program_account_hex"),
            "{}",
            r["error"]
        );
        // With a program account but an unreachable sequencer
        // (127.0.0.1:9 — nothing listens): ok, per-region error statuses.
        let r = invoke(
            "open",
            &json!({
                "state_path": state, "cache_dir": cache, "memory": true,
                "program_account_hex": PROGRAM_ACCOUNT_HEX,
                "sequencer_url": "http://127.0.0.1:9/",
                "session": "bulk-test",
            }),
        );
        assert!(
            r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "{r}"
        );
        let r = invoke(
            "lookup_bulk",
            &json!({ "regions": "germany,france", "session": "bulk-test" }),
        );
        assert!(
            r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "{r}"
        );
        // dispatch() tags the result with the core op name.
        assert_eq!(r["op"].as_str().unwrap(), "lookup_bulk");
        let res = &r["result"];
        assert_eq!(res["count"].as_u64(), Some(2));
        assert_eq!(res["registered_count"].as_u64(), Some(0));
        assert_eq!(res["error_count"].as_u64(), Some(2));
        for region in ["germany", "france"] {
            let s = &res["statuses"][region];
            assert_eq!(s["registered"].as_bool(), Some(false), "{s}");
            assert!(
                s["error"].as_str().unwrap().contains(region),
                "error should name the region: {s}"
            );
        }
        // The statuses were cached: the next open returns them.
        let r = invoke(
            "open",
            &json!({
                "state_path": state, "cache_dir": cache, "memory": true,
                "program_account_hex": PROGRAM_ACCOUNT_HEX,
                "session": "bulk-test",
            }),
        );
        assert!(
            r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "{r}"
        );
        assert_eq!(
            r["result"]["region_statuses"]["germany"]["registered"].as_bool(),
            Some(false)
        );
        // MERGE: a subset fetch (kenya) keeps the previously cached entries.
        let r = invoke(
            "lookup_bulk",
            &json!({ "regions": "kenya", "session": "bulk-test" }),
        );
        assert!(
            r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
            "{r}"
        );
        let r = invoke(
            "open",
            &json!({
                "state_path": state, "cache_dir": cache, "memory": true,
                "program_account_hex": PROGRAM_ACCOUNT_HEX,
                "session": "bulk-test",
            }),
        );
        let cached = r["result"]["region_statuses"].as_object().unwrap();
        for region in ["germany", "france", "kenya"] {
            assert!(cached.contains_key(region), "missing {region}: {cached:?}");
        }
    }

    #[test]
    fn cancel_job_unknown_and_clear_jobs_shape() {
        let r = invoke("cancel_job", &json!({ "job_id": "job-999999" }));
        assert_eq!(r["ok"], json!(false), "{r}");
        assert!(r["error"].as_str().unwrap().contains("unknown job"), "{r}");
        let r = invoke("cancel_job", &json!({}));
        assert_eq!(r["ok"], json!(false), "{r}");
    }

    #[test]
    fn pinned_storage_url_does_not_fall_back_to_public() {
        // Aura's repro: relaunch with storage_url at a dead endpoint;
        // fetch must fail against that endpoint, not silently succeed
        // via the public read fallback with source "storage".
        let (state, cache) = fresh_state();
        let r = invoke(
            "open",
            &json!({
                "state_path": state, "cache_dir": cache,
                "storage_url": "http://127.0.0.1:9",
                "public_storage_url": "http://103.45.247.114:8082",
                "session": "pinned-storage-test",
            }),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(r["result"]["storage_url"], json!("http://127.0.0.1:9"));
        let r = invoke(
            "fetch",
            &json!({
                "region": "thailand", "cid": "zDvZRwzmFakeCidForPinnedTest",
                "md5_hex": "00000000000000000000000000000000",
                "storage_only": true, "session": "pinned-storage-test",
            }),
        );
        assert_eq!(r["ok"], json!(false), "{r}");
        let e = r["error"].as_str().unwrap();
        assert!(e.contains("127.0.0.1:9"), "{e}");
        assert!(!e.contains("103.45.247.114"), "{e}");
    }

    // ---- App wallet regression tests -----------------------------------
    // The sealed-storage bug: create sealed the storage under the
    // built-in password, status parsed it as plaintext JSON, never
    // found the primary account, and dead-ended. These run against a
    // temp wallet dir and an unreachable sequencer (127.0.0.1:9), so
    // the sync fails fast and the partial-success shape is exercised:
    // account + mnemonic first, sync failure as a field.

    const TEST_SEQ: &str = "http://127.0.0.1:9/";

    fn empty_partial() -> PartialCell {
        Arc::new(Mutex::new(None))
    }

    #[test]
    fn wallet_create_then_status_returns_same_account() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wallet");
        let partial = empty_partial();
        let created = create_wallet_at(
            &dir,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &partial,
        )
        .unwrap();
        assert_eq!(created["created"], json!(true), "{created}");
        let hex = created["account_id_hex"].as_str().unwrap().to_string();
        assert_eq!(hex.len(), 64, "{created}");
        let mnemonic = created["mnemonic"].as_str().unwrap();
        assert!(
            mnemonic.split_whitespace().count() >= 12,
            "mnemonic present: {created}"
        );
        // Sync could not reach the sequencer: reported, not fatal.
        assert_eq!(created["sync"], json!("failed"), "{created}");
        assert!(created["sync_error"].is_string(), "{created}");
        // The partial result published the account + mnemonic with the
        // sync still pending, before its outcome was known.
        let early = partial.lock().unwrap().clone().unwrap();
        assert_eq!(early["sync"], json!("pending"), "{early}");
        assert_eq!(early["account_id_hex"], json!(hex), "{early}");
        assert_eq!(early["mnemonic"], json!(mnemonic), "{early}");
        // Status opens the sealed storage and finds the same account.
        let status = wallet_status_value(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap();
        assert_eq!(status["present"], json!(true), "{status}");
        assert_eq!(status["needs_primary"], json!(false), "{status}");
        assert_eq!(status["account_id_hex"], json!(hex), "{status}");
        assert_eq!(
            status["account_id_b58"], created["account_id_b58"],
            "{status}"
        );
        let accounts = status["accounts"].as_array().unwrap();
        assert!(
            accounts.iter().any(|a| a["account_id_hex"] == json!(hex)
                && a["labels"].as_array().unwrap().contains(&json!("primary"))),
            "primary listed with its label: {status}"
        );
        // Wallet dir is owner-only.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "wallet dir mode {mode:o}");
        }
        // Creating again is a plain refusal with a next step, and the
        // existing wallet still reads fine afterwards.
        let again = create_wallet_at(
            &dir,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        );
        assert!(again.unwrap_err().contains("Show my wallet"));
        let status = wallet_status_value(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap();
        assert_eq!(status["account_id_hex"], json!(hex), "{status}");
    }

    #[test]
    fn app_wallet_supplies_initial_key_for_faucet_claim() {
        // A brand-new registrar needs its initial key named to the
        // faucet; the app wallet holds it, so faucet_claim can supply
        // it without the QML caller passing anything.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wallet");
        let created = create_wallet_at(
            &dir,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        )
        .unwrap();
        let hex = created["account_id_hex"].as_str().unwrap().to_string();
        let account = parse_account(&hex).unwrap();
        let key = app_wallet_initial_key(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ, account)
            .expect("app wallet holds its primary account's initial key");
        assert_eq!(key.len(), 66, "{key}");
        let parsed: lee_core::signing_key::SigningKeyState = key.parse().unwrap();
        assert_eq!(
            lee_core::account::AccountId::for_initial_key(&parsed),
            Some(account),
            "initial key must name the registrar account"
        );
        // An account the wallet does not hold (Wallez, pasted) gets
        // no key: the claim goes by account id alone.
        let foreign = parse_account(&"11".repeat(32)).unwrap();
        assert_eq!(
            app_wallet_initial_key(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ, foreign),
            None
        );
        // No wallet on disk: also None, never an error.
        assert_eq!(
            app_wallet_initial_key(
                &tmp.path().join("absent"),
                DEFAULT_WALLET_PASSWORD,
                TEST_SEQ,
                account
            ),
            None
        );
    }

    #[test]
    fn wallet_needs_primary_then_finish_setup() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wallet");
        // A wallet saved on disk with no primary account yet (an
        // interrupted create): init + persist, no account creation.
        ensure_wallet_dir(&dir).unwrap();
        let (wallet, _mnemonic) = WalletCore::new_init_storage(
            dir.join("config.json"),
            dir.join("storage"),
            Some(wallet_overrides(TEST_SEQ).unwrap()),
            DEFAULT_WALLET_PASSWORD,
        )
        .unwrap();
        wallet.store_persistent_data().unwrap();
        drop(wallet);
        let status = wallet_status_value(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap();
        assert_eq!(status["present"], json!(true), "{status}");
        assert_eq!(status["needs_primary"], json!(true), "{status}");
        assert!(status["account_id_hex"].is_null(), "{status}");
        assert!(status["accounts"].is_array(), "{status}");
        // Finish setup creates the primary without needing the sync.
        let ensured = ensure_primary_at(
            &dir,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        )
        .unwrap();
        assert_eq!(ensured["ensured"], json!(true), "{ensured}");
        assert_eq!(ensured["created_primary"], json!(true), "{ensured}");
        assert_eq!(ensured["sync"], json!("failed"), "{ensured}");
        let hex = ensured["account_id_hex"].as_str().unwrap().to_string();
        let status = wallet_status_value(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap();
        assert_eq!(status["needs_primary"], json!(false), "{status}");
        assert_eq!(status["account_id_hex"], json!(hex), "{status}");
        // Finishing again selects the same account instead of failing
        // on the taken label.
        let again = ensure_primary_at(
            &dir,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        )
        .unwrap();
        assert_eq!(again["created_primary"], json!(false), "{again}");
        assert_eq!(again["account_id_hex"], json!(hex), "{again}");
        assert_eq!(again["sync"], json!("pending"), "{again}");
    }

    #[test]
    fn wallet_import_backs_up_previous_wallet() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wallet");
        let created = create_wallet_at(
            &dir,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        )
        .unwrap();
        let old_hex = created["account_id_hex"].as_str().unwrap().to_string();
        // A spent-nullifier cache belonging to the old wallet.
        std::fs::write(dir.join("storage.nullifiers"), b"old-wallet-cache").unwrap();
        let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        let parsed = bip39::Mnemonic::parse(phrase).unwrap();
        let imported = import_wallet_at(
            &dir,
            &parsed,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        )
        .unwrap();
        assert_eq!(imported["imported"], json!(true), "{imported}");
        let new_hex = imported["account_id_hex"].as_str().unwrap().to_string();
        assert_ne!(new_hex, old_hex, "{imported}");
        // The old wallet moved whole to the timestamped backup: its
        // storage still opens to the old account, and its nullifier
        // cache went with it instead of leaking into the new wallet.
        let backup = PathBuf::from(imported["backup_dir"].as_str().unwrap());
        assert!(backup.is_dir(), "backup at {}", backup.display());
        assert_eq!(
            std::fs::read(backup.join("storage.nullifiers")).unwrap(),
            b"old-wallet-cache"
        );
        let new_cache = std::fs::read(dir.join("storage.nullifiers")).unwrap_or_default();
        assert_ne!(new_cache, b"old-wallet-cache");
        let backup_status =
            wallet_status_value(&backup, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap();
        assert_eq!(
            backup_status["account_id_hex"],
            json!(old_hex),
            "{backup_status}"
        );
        let status = wallet_status_value(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap();
        assert_eq!(status["account_id_hex"], json!(new_hex), "{status}");
        // The same phrase in a fresh dir derives the same primary.
        let dir2 = tmp.path().join("wallet2");
        let imported2 = import_wallet_at(
            &dir2,
            &parsed,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        )
        .unwrap();
        assert_eq!(imported2["account_id_hex"], json!(new_hex), "{imported2}");
        assert!(imported2["backup_dir"].is_null(), "{imported2}");
    }

    #[test]
    fn wallet_status_absent_and_unopenable() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wallet");
        let status = wallet_status_value(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap();
        assert_eq!(status["present"], json!(false), "{status}");
        assert_eq!(status["needs_primary"], json!(false), "{status}");
        assert_eq!(status["accounts"], json!([]), "{status}");
        // Finish-setup with no wallet is a plain next step, not a crash.
        let e = ensure_primary_at(
            &dir,
            DEFAULT_WALLET_PASSWORD,
            TEST_SEQ,
            &SyncPolicy::fast_fail(),
            &empty_partial(),
        )
        .unwrap_err();
        assert!(e.contains("Generate a new one"), "{e}");
        // Corrupt storage: an error that names the recovery path.
        ensure_wallet_dir(&dir).unwrap();
        std::fs::write(dir.join("config.json"), b"{}").unwrap();
        std::fs::write(dir.join("storage"), b"not a wallet").unwrap();
        let e = wallet_status_value(&dir, DEFAULT_WALLET_PASSWORD, TEST_SEQ).unwrap_err();
        assert!(e.contains("Import your recovery phrase"), "{e}");
        // The backup move refuses layouts that are not a wallet folder.
        assert!(wallet_backup_candidate(std::path::Path::new("/")).is_err());
    }

    #[test]
    fn wallet_ops_are_single_flight() {
        assert!(try_acquire_wallet_op());
        assert!(!try_acquire_wallet_op(), "second wallet op refused");
        release_wallet_op();
        assert!(try_acquire_wallet_op());
        release_wallet_op();
    }
}
