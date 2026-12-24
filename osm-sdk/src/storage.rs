//! Logos Storage (Codex) client: streaming put/get of region snapshots.
//!
//! The prize's flow is *download from Geofabrik → verify → store in Logos
//! Storage → register the CID on LEZ*. Map data is public, so nothing here
//! encrypts — the integrity story is Geofabrik's published MD5 (recorded
//! on-chain next to the CID), not secrecy.
//!
//! Region PBFs reach multiple GB, so both directions stream:
//!
//! - **put** — `POST /api/storage/v1/data` with the file's bytes wrapped in
//!   a `ReaderStream` (constant memory; `Content-Length` set from the file
//!   metadata). The response body is the CID.
//! - **get** — `GET /api/storage/v1/data/{cid}/network/stream`, consumed
//!   chunk-by-chunk straight to disk while a streaming MD5 runs alongside
//!   (so a fetched snapshot can be re-verified against the chain's checksum
//!   without a second pass).
//!
//! Transient transport failures (connect/timeout/5xx/429; 404 on get, which
//! can be propagation delay) retry with backoff via [`crate::retry`]; other
//! 4xx are fatal. Request shapes proven against a real Codex node in the
//! vault build.
//!
//! [`Storage`] is a trait with an in-memory implementation
//! ([`MemoryStorage`]) so the SDK facade, the CLI, and tests run hermetically
//!; [`CodexStorage`] talks to a real node.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use bytes::Bytes;
use futures::StreamExt;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

use crate::geofabrik::DownloadOutcome;
use crate::retry::{retry_transient, RetryErr};
use crate::verify::Md5Stream;

/// What came back from storing bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredObject {
    /// The Logos Storage CID (content address / locator).
    pub cid: String,
    /// Size stored, bytes.
    pub bytes: u64,
}

/// A Logos Storage backend. All operations stream where the backend supports
/// it; the default `put_file` / `get_to_file` buffer (fine for the in-memory
/// backend), and [`CodexStorage`] overrides both with true streaming.
///
/// Uses native async-fn-in-trait deliberately: the SDK awaits these directly
/// (never `tokio::spawn`s them, never dyn-dispatches), so `Send` futures are
/// not required.
#[allow(async_fn_in_trait)]
pub trait Storage: Send + Sync {
    /// Store an in-memory buffer.
    async fn put_bytes(&self, data: Bytes) -> Result<StoredObject>;
    /// Store a file (streaming where the backend supports it).
    async fn put_file(&self, path: &Path) -> Result<StoredObject> {
        let data = tokio::fs::read(path)
            .await
            .with_context(|| format!("reading {}", path.display()))?;
        self.put_bytes(data.into()).await
    }
    /// Fetch an object fully into memory.
    async fn get_bytes(&self, cid: &str) -> Result<Bytes>;
    /// Fetch an object to a file, MD5-ing as it lands.
    async fn get_to_file(&self, cid: &str, dest: &Path) -> Result<DownloadOutcome> {
        let data = self.get_bytes(cid).await?;
        let mut hasher = Md5Stream::new();
        hasher.update(&data);
        tokio::fs::write(dest, &data)
            .await
            .with_context(|| format!("writing {}", dest.display()))?;
        Ok(DownloadOutcome {
            path: dest.to_path_buf(),
            bytes: hasher.len(),
            md5: hasher.finalize(),
        })
    }

    /// Attach a live progress cell for streaming put/get. The default is a
    /// no-op (the in-memory backend buffers, so there is nothing to report);
    /// `CodexStorage` overrides it to tick bytes over the wire.
    fn with_progress(self, _p: crate::progress::Progress) -> Self
    where
        Self: Sized,
    {
        self
    }
}

/// A real Logos Storage / Codex node over HTTP.
#[derive(Debug, Clone)]
pub struct CodexStorage {
    http: reqwest::Client,
    base: String,
    /// Optional live progress cell ticked while a `put_file`/`get_to_file`
    /// streams. Absent by default; the FFI host/fetch job sets it.
    progress: Option<crate::progress::Progress>,
}

/// The standard local Logos Storage endpoint (the node Basecamp runs,
/// or the Docker node in the README).
pub const LOCAL_STORAGE_URL: &str = "http://127.0.0.1:8080";

/// The verified public read-only storage endpoint reads fall back to
/// when no local node answers. It is a read-only proxy (only CID
/// streams are served); the host is temporary (expires 2026-12-29), so
/// the endpoint stays configurable in advanced settings and clearing
/// it there sticks.
pub const DEFAULT_PUBLIC_STORAGE_URL: &str = "http://103.45.247.114:8082";

impl CodexStorage {
    /// `base` is the Codex REST endpoint, e.g. `http://127.0.0.1:8080`.
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::new(),
            base: {
                let b: String = base.into();
                b.trim_end_matches('/').to_string()
            },
            progress: None,
        }
    }

    /// The REST endpoint this client talks to.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// Is a storage node answering at this endpoint? A short-timeout
    /// `GET /api/storage/v1/data`: a local node answers 200, the
    /// read-only public proxy answers 403 (it serves only CID streams),
    /// and both prove a storage endpoint is there. Anything else —
    /// connection refused, timeout, another service — is unreachable.
    pub async fn probe(&self) -> bool {
        let url = format!("{}/api/storage/v1/data", self.base);
        match self
            .http
            .get(&url)
            .timeout(std::time::Duration::from_millis(1500))
            .send()
            .await
        {
            Ok(resp) => matches!(resp.status().as_u16(), 200 | 403),
            Err(_) => false,
        }
    }
}

/// Where reads will come from after auto-detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageSource {
    /// The user's own node answered (writes go here too).
    Local,
    /// No local node; reads fall back to the public node. Writes still
    /// need a local node — hosting stores bytes on your own node.
    Public,
    /// The user pinned a custom endpoint in advanced settings.
    Configured,
    /// Nothing answered.
    None,
}

impl StorageSource {
    /// Stable wire name for the FFI/QML status line.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Public => "public",
            Self::Configured => "configured",
            Self::None => "none",
        }
    }

    /// One plain sentence for the status line.
    #[must_use]
    pub const fn plain(&self) -> &'static str {
        match self {
            Self::Local => "Storage: your local node is answering.",
            Self::Public => {
                "Storage: no local node found, reading from the public node. Hosting needs your own node."
            }
            Self::Configured => "Storage: using the endpoint from advanced settings.",
            Self::None => {
                "Storage: no node found. Start Logos Storage in Basecamp, or set an endpoint in advanced settings."
            }
        }
    }
}

/// The result of probing the candidate endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageDetection {
    pub source: StorageSource,
    /// The endpoint reads use first.
    pub read_url: String,
    /// The endpoint writes use, when a writable node answered.
    pub write_url: Option<String>,
    pub local_reachable: bool,
    pub public_reachable: bool,
}

/// Pure detection decision, split from the probing so the journey is
/// unit-testable: a pinned custom endpoint wins; otherwise a reachable
/// local node serves reads and writes; otherwise reads fall back to a
/// reachable public node and writes have nowhere to go.
#[must_use]
pub fn decide_storage(
    configured: Option<&str>,
    local_reachable: bool,
    public_url: Option<&str>,
    public_reachable: bool,
) -> StorageDetection {
    if let Some(url) = configured.filter(|u| !u.trim().is_empty()) {
        let url = url.trim().trim_end_matches('/').to_string();
        return StorageDetection {
            source: StorageSource::Configured,
            read_url: url.clone(),
            write_url: Some(url),
            local_reachable,
            public_reachable,
        };
    }
    if local_reachable {
        return StorageDetection {
            source: StorageSource::Local,
            read_url: LOCAL_STORAGE_URL.to_string(),
            write_url: Some(LOCAL_STORAGE_URL.to_string()),
            local_reachable,
            public_reachable,
        };
    }
    if let Some(url) = public_url.filter(|u| !u.trim().is_empty() && public_reachable) {
        return StorageDetection {
            source: StorageSource::Public,
            read_url: url.trim().trim_end_matches('/').to_string(),
            write_url: None,
            local_reachable,
            public_reachable,
        };
    }
    StorageDetection {
        source: StorageSource::None,
        read_url: LOCAL_STORAGE_URL.to_string(),
        write_url: None,
        local_reachable,
        public_reachable,
    }
}

/// Probe the local node and (when configured) the public node, then
/// decide. `configured` is the user's advanced-settings override; the
/// standard local URL counts as no override, so saved defaults from
/// older versions still auto-detect.
pub async fn detect_storage(
    configured: Option<&str>,
    public_url: Option<&str>,
) -> StorageDetection {
    let configured = configured.filter(|u| {
        let u = u.trim().trim_end_matches('/');
        !u.is_empty() && u != LOCAL_STORAGE_URL
    });
    if configured.is_some() {
        return decide_storage(configured, false, public_url, false);
    }
    let local = CodexStorage::new(LOCAL_STORAGE_URL).probe().await;
    let public = match public_url.filter(|u| !u.trim().is_empty()) {
        Some(url) if !local => CodexStorage::new(url).probe().await,
        _ => false,
    };
    decide_storage(None, local, public_url, public)
}

/// Reads try the primary node first and fall back to the public node;
/// writes go to the primary only. This is what lets a fresh install
/// restore registered snapshots before its own storage node is running,
/// while hosting still stores bytes on the user's node.
#[derive(Debug, Clone)]
pub struct FallbackStorage {
    primary: CodexStorage,
    fallback: Option<CodexStorage>,
}

impl FallbackStorage {
    pub fn new(primary: CodexStorage, fallback: Option<CodexStorage>) -> Self {
        // A fallback identical to the primary would only repeat the
        // same failure more slowly.
        let fallback = fallback.filter(|f| f.base() != primary.base());
        Self { primary, fallback }
    }

    /// The primary (write) endpoint.
    pub fn primary_base(&self) -> &str {
        self.primary.base()
    }

    /// The read-fallback endpoint, when one is configured.
    pub fn fallback_base(&self) -> Option<&str> {
        self.fallback.as_ref().map(CodexStorage::base)
    }
}

impl Storage for FallbackStorage {
    async fn put_bytes(&self, data: Bytes) -> Result<StoredObject> {
        self.primary.put_bytes(data).await
    }

    async fn put_file(&self, path: &Path) -> Result<StoredObject> {
        self.primary.put_file(path).await
    }

    async fn get_bytes(&self, cid: &str) -> Result<Bytes> {
        match self.primary.get_bytes(cid).await {
            Ok(bytes) => Ok(bytes),
            Err(primary_err) if crate::progress::is_cancelled(&primary_err) => {
                Err(primary_err)
            }
            Err(primary_err) => match &self.fallback {
                Some(fallback) => fallback.get_bytes(cid).await.map_err(|fallback_err| {
                    anyhow::anyhow!(
                        "storage read failed on {} ({primary_err:#}) and on the public node {} ({fallback_err:#})",
                        self.primary.base(),
                        fallback.base()
                    )
                }),
                None => Err(primary_err),
            },
        }
    }

    async fn get_to_file(&self, cid: &str, dest: &Path) -> Result<DownloadOutcome> {
        match self.primary.get_to_file(cid, dest).await {
            Ok(outcome) => Ok(outcome),
            // Cancellation is not a storage failure: no public fallback.
            Err(primary_err) if crate::progress::is_cancelled(&primary_err) => {
                Err(primary_err)
            }
            Err(primary_err) => match &self.fallback {
                Some(fallback) => fallback.get_to_file(cid, dest).await.map_err(|fallback_err| {
                    anyhow::anyhow!(
                        "storage read failed on {} ({primary_err:#}) and on the public node {} ({fallback_err:#})",
                        self.primary.base(),
                        fallback.base()
                    )
                }),
                None => Err(primary_err),
            },
        }
    }

    fn with_progress(mut self, p: crate::progress::Progress) -> Self {
        self.primary = self.primary.with_progress(p.clone());
        self.fallback = self.fallback.map(|f| f.with_progress(p));
        self
    }
}

impl Storage for CodexStorage {
    async fn put_bytes(&self, data: Bytes) -> Result<StoredObject> {
        let len = data.len() as u64;
        let cid = retry_transient(|| {
            let body = data.clone();
            async move {
                let resp = self
                    .http
                    .post(format!("{}/api/storage/v1/data", self.base))
                    .header("Content-Type", "application/octet-stream")
                    .header("Content-Length", len.to_string())
                    .body(body)
                    .send()
                    .await
                    .map_err(|e| {
                        RetryErr::Transient(anyhow::anyhow!("POST /api/storage/v1/data: {e}"))
                    })?;
                let status = resp.status();
                if !status.is_success() {
                    let err = anyhow::anyhow!("codex put failed: {status}");
                    return Err(if crate::retry::status_is_transient(status.as_u16()) {
                        RetryErr::Transient(err)
                    } else {
                        RetryErr::Fatal(err)
                    });
                }
                resp.text()
                    .await
                    .map(|t| t.trim().trim_matches('"').to_owned())
                    .map_err(|e| {
                        RetryErr::Transient(anyhow::anyhow!("reading codex put body: {e}"))
                    })
            }
        })
        .await?;
        Ok(StoredObject { cid, bytes: len })
    }

    async fn put_file(&self, path: &Path) -> Result<StoredObject> {
        let len = tokio::fs::metadata(path)
            .await
            .with_context(|| format!("stat {}", path.display()))?
            .len();

        // A retried upload re-opens the file and restarts the body from the
        // beginning, so the stream is built inside the retry closure. The
        // progress cell (if any) marks the storing phase and is reset on each
        // attempt so a retry's bar restarts from zero rather than overscrolling.
        let progress = self.progress.clone();
        let cid = retry_transient(|| async {
            if let Some(p) = &progress {
                p.begin(crate::progress::Phase::Storing, len);
            }
            let file = tokio::fs::File::open(path)
                .await
                .map_err(|e| RetryErr::Fatal(anyhow::anyhow!("open {}: {e}", path.display())))?;
            // Wrap the reader stream so each chunk pulled by reqwest's HTTP
            // encoder ticks the live progress cell — the upload is the slow
            // phase for GB-scale files, so this is what makes the bar move.
            let stream = ReaderStream::with_capacity(file, 1 << 20);
            let body: reqwest::Body = match &progress {
                Some(p) => {
                    use futures::StreamExt as _;
                    let pc = p.clone();
                    reqwest::Body::wrap_stream(stream.map(move |res| {
                        if pc.is_cancelled() {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::Interrupted,
                                "job cancelled",
                            ));
                        }
                        if let Ok(ref b) = res {
                            pc.add(b.len() as u64);
                        }
                        res
                    }))
                }
                None => reqwest::Body::wrap_stream(stream),
            };
            let resp = self
                .http
                .post(format!("{}/api/storage/v1/data", self.base))
                .header("Content-Type", "application/octet-stream")
                .header("Content-Length", len.to_string())
                .body(body)
                .send()
                .await
                .map_err(|e| {
                    // A connection failure here almost always means no Logos
                    // Storage node is running at the configured URL — the file
                    // already downloaded to the cache; this step uploads it to
                    // the storage node so others can fetch it by CID. Surface
                    // that plainly instead of reqwest's opaque "error sending
                    // request for url".
                    if e.is_connect() {
                        RetryErr::Fatal(anyhow::anyhow!(
                            "Logos Storage node at {} did not respond — is a \
                             storage node running there? (the file downloaded \
                             fine; this step uploads it to the storage node)",
                            self.base
                        ))
                    } else if e.is_timeout() {
                        RetryErr::Transient(anyhow::anyhow!(
                            "storage node timed out during PUT: {e}"
                        ))
                    } else {
                        RetryErr::Transient(anyhow::anyhow!("POST /api/storage/v1/data: {e}"))
                    }
                })?;
            let status = resp.status();
            if !status.is_success() {
                let err = anyhow::anyhow!("codex put failed: {status}");
                return Err(if crate::retry::status_is_transient(status.as_u16()) {
                    RetryErr::Transient(err)
                } else {
                    RetryErr::Fatal(err)
                });
            }
            resp.text()
                .await
                .map(|t| t.trim().trim_matches('"').to_owned())
                .map_err(|e| RetryErr::Transient(anyhow::anyhow!("reading codex put body: {e}")))
        })
        .await?;
        Ok(StoredObject { cid, bytes: len })
    }

    async fn get_bytes(&self, cid: &str) -> Result<Bytes> {
        // A 404 can be propagation delay, so it is retried too.
        retry_transient(|| async {
            let resp = self
                .http
                .get(format!(
                    "{}/api/storage/v1/data/{cid}/network/stream",
                    self.base
                ))
                .send()
                .await
                .map_err(|e| RetryErr::Transient(anyhow::anyhow!("GET codex data: {e}")))?;
            let status = resp.status();
            if !status.is_success() {
                let transient =
                    crate::retry::status_is_transient(status.as_u16()) || status.as_u16() == 404;
                let err = anyhow::anyhow!("codex get failed: {status}");
                return Err(if transient {
                    RetryErr::Transient(err)
                } else {
                    RetryErr::Fatal(err)
                });
            }
            resp.bytes()
                .await
                .map_err(|e| RetryErr::Transient(anyhow::anyhow!("reading object bytes: {e}")))
        })
        .await
    }

    async fn get_to_file(&self, cid: &str, dest: &Path) -> Result<DownloadOutcome> {
        let url = format!("{}/api/storage/v1/data/{cid}/network/stream", self.base);
        retry_transient(|| async {
            let resp = self
                .http
                .get(&url)
                .send()
                .await
                .map_err(|e| RetryErr::Transient(anyhow::anyhow!("GET {url}: {e}")))?;
            let status = resp.status();
            if !status.is_success() {
                let transient =
                    crate::retry::status_is_transient(status.as_u16()) || status.as_u16() == 404;
                let err = anyhow::anyhow!("GET {url}: {status}");
                return Err(if transient {
                    RetryErr::Transient(err)
                } else {
                    RetryErr::Fatal(err)
                });
            }
            let total = resp.content_length();
            if let Some(p) = &self.progress {
                p.begin(crate::progress::Phase::Downloading, total.unwrap_or(0));
            }
            let mut hasher = Md5Stream::new();
            let file = tokio::fs::File::create(dest)
                .await
                .map_err(|e| RetryErr::Fatal(anyhow::anyhow!("create {}: {e}", dest.display())))?;
            let mut writer = tokio::io::BufWriter::with_capacity(1 << 20, file);
            let mut stream = resp.bytes_stream();
            loop {
                let next = match &self.progress {
                    Some(p) => {
                        let mut tick = tokio::time::interval(
                            std::time::Duration::from_millis(200),
                        );
                        loop {
                            tokio::select! {
                                c = stream.next() => break c,
                                _ = tick.tick() => {
                                    if p.is_cancelled() {
                                        drop(writer);
                                        let _ = tokio::fs::remove_file(dest).await;
                                        return Err(RetryErr::Fatal(
                                            crate::progress::Cancelled.into(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    None => stream.next().await,
                };
                let Some(chunk) = next else { break };
                let chunk: Bytes =
                    chunk.map_err(|e| RetryErr::Transient(anyhow::anyhow!("stream {url}: {e}")))?;
                hasher.update(&chunk);
                writer.write_all(&chunk).await.map_err(|e| {
                    RetryErr::Fatal(anyhow::anyhow!("write {}: {e}", dest.display()))
                })?;
                if let Some(p) = &self.progress {
                    p.add(chunk.len() as u64);
                }
            }
            writer
                .flush()
                .await
                .map_err(|e| RetryErr::Fatal(anyhow::anyhow!("flush {}: {e}", dest.display())))?;
            Ok(DownloadOutcome {
                path: dest.to_path_buf(),
                bytes: hasher.len(),
                md5: hasher.finalize(),
            })
        })
        .await
    }

    fn with_progress(mut self, p: crate::progress::Progress) -> Self {
        self.progress = Some(p);
        self
    }
}

/// In-memory backend for tests, examples, and offline demos.
#[derive(Default, Clone)]
pub struct MemoryStorage {
    inner: std::sync::Arc<Mutex<HashMap<String, Bytes>>>,
}

impl MemoryStorage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of stored objects.
    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().len()
    }

    /// True when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.inner.lock().unwrap().is_empty()
    }
}

impl Storage for MemoryStorage {
    async fn put_bytes(&self, data: Bytes) -> Result<StoredObject> {
        use sha2::{Digest, Sha256};
        let cid = hex::encode(Sha256::digest(&data));
        self.inner.lock().unwrap().insert(cid.clone(), data.clone());
        Ok(StoredObject {
            cid,
            bytes: data.len() as u64,
        })
    }

    async fn get_bytes(&self, cid: &str) -> Result<Bytes> {
        self.inner
            .lock()
            .unwrap()
            .get(cid)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("not found: {cid}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_roundtrip() {
        let s = MemoryStorage::new();
        assert!(s.is_empty());
        let stored = s
            .put_bytes(Bytes::from_static(b"osm pbf bytes"))
            .await
            .unwrap();
        assert_eq!(s.len(), 1);
        let back = s.get_bytes(&stored.cid).await.unwrap();
        assert_eq!(&back[..], b"osm pbf bytes");
        assert!(s.get_bytes("bogus").await.is_err());
    }

    #[tokio::test]
    async fn memory_get_to_file_hashes() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.pbf");
        let s = MemoryStorage::new();
        let stored = s
            .put_bytes(Bytes::from_static(b"the quick brown fox"))
            .await
            .unwrap();
        let out = s.get_to_file(&stored.cid, &dest).await.unwrap();
        assert_eq!(out.bytes, 19);
        assert_eq!(
            hex::encode(out.md5),
            hex::encode(crate::verify::md5_bytes(b"the quick brown fox"))
        );
        assert_eq!(std::fs::read(&dest).unwrap(), b"the quick brown fox");
    }

    #[tokio::test]
    async fn memory_put_file_default_impl() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.pbf");
        std::fs::write(&src, b"file body").unwrap();
        let s = MemoryStorage::new();
        let stored = s.put_file(&src).await.unwrap();
        assert_eq!(stored.bytes, 9);
        assert_eq!(&s.get_bytes(&stored.cid).await.unwrap()[..], b"file body");
    }

    #[test]
    fn codex_urls_well_formed() {
        let c = CodexStorage::new("http://127.0.0.1:8080/");
        assert_eq!(c.base(), "http://127.0.0.1:8080");
    }

    #[test]
    fn detection_prefers_local_then_public_then_none() {
        // Local node answering: reads and writes stay local, even with a
        // public node configured.
        let d = decide_storage(None, true, Some("https://public.example"), true);
        assert_eq!(d.source, StorageSource::Local);
        assert_eq!(d.read_url, LOCAL_STORAGE_URL);
        assert_eq!(d.write_url.as_deref(), Some(LOCAL_STORAGE_URL));
        // No local node, public answering: reads fall back, writes have
        // nowhere to go (hosting needs your own node).
        let d = decide_storage(None, false, Some("https://public.example/"), true);
        assert_eq!(d.source, StorageSource::Public);
        assert_eq!(d.read_url, "https://public.example");
        assert_eq!(d.write_url, None);
        // Public configured but not answering: no silent dead endpoint.
        let d = decide_storage(None, false, Some("https://public.example"), false);
        assert_eq!(d.source, StorageSource::None);
        // Nothing configured, nothing answering.
        let d = decide_storage(None, false, None, false);
        assert_eq!(d.source, StorageSource::None);
        assert_eq!(d.write_url, None);
        // A pinned advanced endpoint wins over detection.
        let d = decide_storage(Some("http://10.0.0.2:8080/"), true, None, false);
        assert_eq!(d.source, StorageSource::Configured);
        assert_eq!(d.read_url, "http://10.0.0.2:8080");
        assert_eq!(d.write_url.as_deref(), Some("http://10.0.0.2:8080"));
        // Every source has one plain status sentence.
        for source in [
            StorageSource::Local,
            StorageSource::Public,
            StorageSource::Configured,
            StorageSource::None,
        ] {
            assert!(source.plain().starts_with("Storage: "));
        }
    }

    #[tokio::test]
    async fn probe_unreachable_endpoint_is_false() {
        // Nothing listens on 127.0.0.1:9; detection must say so quickly
        // instead of hanging the open flow.
        assert!(!CodexStorage::new("http://127.0.0.1:9").probe().await);
        let d = detect_storage(None, Some("http://127.0.0.1:9")).await;
        // The local node may or may not run on the test machine; either
        // way the dead public endpoint is never chosen.
        assert_ne!(d.source, StorageSource::Public);
        assert!(!d.public_reachable);
    }

    #[test]
    fn fallback_drops_duplicate_endpoint() {
        let s = FallbackStorage::new(
            CodexStorage::new(LOCAL_STORAGE_URL),
            Some(CodexStorage::new("http://127.0.0.1:8080/")),
        );
        assert_eq!(s.fallback_base(), None);
        let s = FallbackStorage::new(
            CodexStorage::new(LOCAL_STORAGE_URL),
            Some(CodexStorage::new("https://public.example")),
        );
        assert_eq!(s.primary_base(), LOCAL_STORAGE_URL);
        assert_eq!(s.fallback_base(), Some("https://public.example"));
    }
}
