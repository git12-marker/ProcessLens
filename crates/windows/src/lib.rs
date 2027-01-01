//! processlens-windows — native read-only Windows process inspector.
//!
//! Strict privacy & security contract:
//! - Zero network calls (Authenticode checks use `WTD_CACHE_ONLY_URL_RETRIEVAL`
//!   and `WTD_REVOCATION_CHECK_NONE` only).
//! - Read-only handle rights (`PROCESS_QUERY_LIMITED_INFORMATION` for baseline,
//!   token, and optional class-60 command line; `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`
//!   for on-demand module enumeration only).
//! - Zero enrichment calls during `sample_processes()`, verified by atomic counters.
//! - `verify_signature(key)` never accepts a path from the caller; it uses only
//!   paths resolved by the inspector for that verified `ProcessKey`.

pub mod baseline;
pub mod cache;
pub mod cmdline;
pub mod error;
pub mod handle;
pub mod modules;
pub mod network;
pub mod services;
pub mod signature;
pub mod token;

pub use baseline::SampleError;
pub use handle::recorded_access_masks;

use baseline::{
    BaselineSampler, query_process_image_path, query_process_memory, verify_process_identity,
};
use cache::BoundedLru;
use error::now_unix_ms;
use processlens_core::{
    Capabilities, EndpointList, Field, FileMetadata, ModuleList, ProcessKey, ProcessRecord,
    QuickDetail, ServiceList, SignatureInfo, SystemInspector, UnavailableReason, build_pid_index,
    classify_parent_link,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const FILE_CACHE_CAPACITY: usize = 2_000;
const DETAIL_CACHE_CAPACITY: usize = 512;

type FileCacheKey = (String, u64, i64);

/// Snapshot of how many times each on-demand enrichment collector has been invoked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EnrichmentCallCounts {
    pub cmdline: u64,
    pub modules: u64,
    pub network: u64,
    pub services: u64,
    pub signature: u64,
    pub token: u64,
}

#[derive(Default)]
struct AtomicEnrichmentCounts {
    cmdline: AtomicU64,
    modules: AtomicU64,
    network: AtomicU64,
    services: AtomicU64,
    signature: AtomicU64,
    token: AtomicU64,
}

impl AtomicEnrichmentCounts {
    fn snapshot(&self) -> EnrichmentCallCounts {
        EnrichmentCallCounts {
            cmdline: self.cmdline.load(Ordering::Relaxed),
            modules: self.modules.load(Ordering::Relaxed),
            network: self.network.load(Ordering::Relaxed),
            services: self.services.load(Ordering::Relaxed),
            signature: self.signature.load(Ordering::Relaxed),
            token: self.token.load(Ordering::Relaxed),
        }
    }
}

struct InspectorState {
    last_snapshot: Vec<ProcessRecord>,
    last_snapshot_at_ms: i64,
    known_paths: HashMap<ProcessKey, String>,
    signature_cache: BoundedLru<FileCacheKey, Field<SignatureInfo>>,
    metadata_cache: BoundedLru<FileCacheKey, Field<FileMetadata>>,
    modules_cache: BoundedLru<ProcessKey, Field<ModuleList>>,
    network_cache: BoundedLru<ProcessKey, Field<EndpointList>>,
    services_cache: BoundedLru<ProcessKey, Field<ServiceList>>,
    quick_detail_cache: BoundedLru<ProcessKey, QuickDetail>,
}

impl InspectorState {
    fn new() -> Self {
        Self {
            last_snapshot: Vec::new(),
            last_snapshot_at_ms: 0,
            known_paths: HashMap::new(),
            signature_cache: BoundedLru::new(FILE_CACHE_CAPACITY),
            metadata_cache: BoundedLru::new(FILE_CACHE_CAPACITY),
            modules_cache: BoundedLru::new(DETAIL_CACHE_CAPACITY),
            network_cache: BoundedLru::new(DETAIL_CACHE_CAPACITY),
            services_cache: BoundedLru::new(DETAIL_CACHE_CAPACITY),
            quick_detail_cache: BoundedLru::new(DETAIL_CACHE_CAPACITY),
        }
    }
}

/// Native read-only Windows implementation of [`SystemInspector`].
///
/// Locking discipline: `sampler` and `state` are never held simultaneously, so
/// baseline sampling does not block concurrent worker enrichment calls.
pub struct WindowsInspector {
    sampler: Mutex<BaselineSampler>,
    state: Mutex<InspectorState>,
    counts: AtomicEnrichmentCounts,
    is_elevated: bool,
}

impl Default for WindowsInspector {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsInspector {
    pub fn new() -> Self {
        Self {
            sampler: Mutex::new(BaselineSampler::new()),
            state: Mutex::new(InspectorState::new()),
            counts: AtomicEnrichmentCounts::default(),
            is_elevated: token::is_current_process_elevated(),
        }
    }

    /// Return cumulative invocation counts for every on-demand enrichment collector.
    pub fn enrichment_call_counts(&self) -> EnrichmentCallCounts {
        self.counts.snapshot()
    }

    /// Return the logical CPU count reported by the OS.
    pub fn logical_cpus(&self) -> u32 {
        self.lock_sampler().logical_cpus()
    }

    fn lock_sampler(&self) -> std::sync::MutexGuard<'_, BaselineSampler> {
        self.sampler.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, InspectorState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn resolve_path(&self, key: &ProcessKey) -> Field<String> {
        if let Some(path) = self.lock_state().known_paths.get(key).cloned() {
            return Field::Available(path);
        }
        if let Err(reason) = verify_process_identity(key) {
            return Field::Unavailable(reason);
        }
        let queried = query_process_image_path(key.pid);
        if let Field::Available(ref path) = queried {
            self.lock_state().known_paths.insert(*key, path.clone());
        }
        queried
    }

    fn cached_file_metadata(&self, path: &str) -> Field<FileMetadata> {
        let Some((size, mtime_ms)) = signature::file_fingerprint(path) else {
            return signature::read_file_metadata(path);
        };
        let cache_key = (path.to_ascii_lowercase(), size, mtime_ms);
        if let Some(cached) = self.lock_state().metadata_cache.get(&cache_key) {
            return cached;
        }
        let meta = signature::read_file_metadata(path);
        self.lock_state()
            .metadata_cache
            .insert(cache_key, meta.clone());
        meta
    }

    fn cached_signature(&self, path: &str) -> Field<SignatureInfo> {
        let fp = signature::file_fingerprint(path);
        if let Some((size, mtime_ms)) = fp {
            let cache_key = (path.to_ascii_lowercase(), size, mtime_ms);
            if let Some(cached) = self.lock_state().signature_cache.get(&cache_key) {
                return cached;
            }
            let sig = signature::verify_embedded_signature(path);
            self.lock_state()
                .signature_cache
                .insert(cache_key, sig.clone());
            return sig;
        }
        signature::verify_embedded_signature(path)
    }

    fn peek_cached_signature(&self, path: &str) -> Option<Field<SignatureInfo>> {
        let (size, mtime_ms) = signature::file_fingerprint(path)?;
        let cache_key = (path.to_ascii_lowercase(), size, mtime_ms);
        self.lock_state().signature_cache.get(&cache_key)
    }
}

impl SystemInspector for WindowsInspector {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            platform: "windows".into(),
            is_elevated: self.is_elevated,
            class60_enabled: cfg!(feature = "class60"),
            signature_cache_only: true,
        }
    }

    fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
        let records = {
            let mut sampler = self.lock_sampler();
            sampler.sample().map_err(|e| e.to_string())?
        };
        let now_ms = now_unix_ms();

        let mut active: BTreeSet<ProcessKey> = BTreeSet::new();
        let mut guard = self.lock_state();
        for rec in &records {
            active.insert(rec.key);
            if let Field::Available(ref path) = rec.image_path {
                guard.known_paths.insert(rec.key, path.clone());
            }
        }
        guard.known_paths.retain(|k, _| active.contains(k));
        guard.modules_cache.retain_keys(&active);
        guard.network_cache.retain_keys(&active);
        guard.services_cache.retain_keys(&active);
        guard.quick_detail_cache.retain_keys(&active);
        guard.last_snapshot = records.clone();
        guard.last_snapshot_at_ms = now_ms;
        Ok(records)
    }

    fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
        let observed_at_ms = now_unix_ms();

        let identity_status = verify_process_identity(key);
        let image_path = match identity_status {
            Ok(()) => self.resolve_path(key),
            Err(reason) => self
                .lock_state()
                .known_paths
                .get(key)
                .cloned()
                .map(Field::Available)
                .unwrap_or(Field::Unavailable(reason)),
        };

        let (working_set_bytes, private_working_set_bytes, commit_bytes, command_line, tok) =
            match identity_status {
                Ok(()) => {
                    let (ws, pws, commit) = query_process_memory(key.pid);
                    self.counts.cmdline.fetch_add(1, Ordering::Relaxed);
                    let cmd = cmdline::query_command_line(key.pid);
                    self.counts.token.fetch_add(1, Ordering::Relaxed);
                    let t = token::query_user_elevation_session(key.pid);
                    (ws, pws, commit, cmd, t)
                }
                Err(reason) => (
                    Field::Unavailable(reason),
                    Field::Unavailable(reason),
                    Field::Unavailable(reason),
                    Field::Unavailable(reason),
                    token::TokenSummary {
                        user: Field::Unavailable(reason),
                        session_id: Field::Unavailable(reason),
                        elevation: Field::Unavailable(reason),
                    },
                ),
            };

        let (file_metadata, cached_sig) = match &image_path {
            Field::Available(path) => (
                self.cached_file_metadata(path),
                self.peek_cached_signature(path),
            ),
            Field::Unavailable(reason) => (Field::Unavailable(*reason), None),
        };

        let parent_link = {
            let guard = self.lock_state();
            if let Some(rec) = guard.last_snapshot.iter().find(|r| r.key == *key) {
                let by_pid = build_pid_index(&guard.last_snapshot);
                classify_parent_link(
                    rec,
                    &by_pid,
                    &guard.last_snapshot,
                    guard.last_snapshot_at_ms,
                )
            } else {
                None
            }
        };

        let detail = QuickDetail {
            key: *key,
            observed_at_ms,
            image_path,
            command_line,
            user: tok.user,
            session_id: tok.session_id,
            elevation: tok.elevation,
            parent_link,
            signature: cached_sig,
            file_metadata,
            working_set_bytes,
            private_working_set_bytes,
            commit_bytes,
        };
        self.lock_state()
            .quick_detail_cache
            .insert(*key, detail.clone());
        detail
    }

    fn modules(&self, key: &ProcessKey, refresh: bool) -> Field<ModuleList> {
        if !refresh && let Some(cached) = self.lock_state().modules_cache.get(key) {
            return cached;
        }
        if let Err(reason) = verify_process_identity(key) {
            return Field::Unavailable(reason);
        }
        self.counts.modules.fetch_add(1, Ordering::Relaxed);
        let result = modules::collect_modules(key.pid);
        if key.is_verified()
            && let Err(reason) = verify_process_identity(key)
        {
            return Field::Unavailable(reason);
        }
        self.lock_state().modules_cache.insert(*key, result.clone());
        result
    }

    fn network_endpoints(&self, key: &ProcessKey, refresh: bool) -> Field<EndpointList> {
        if !refresh && let Some(cached) = self.lock_state().network_cache.get(key) {
            return cached;
        }
        if let Err(reason) = verify_process_identity(key) {
            return Field::Unavailable(reason);
        }
        self.counts.network.fetch_add(1, Ordering::Relaxed);
        let result = network::collect_network_endpoints(key.pid);
        if key.is_verified()
            && let Err(reason) = verify_process_identity(key)
        {
            return Field::Unavailable(reason);
        }
        self.lock_state().network_cache.insert(*key, result.clone());
        result
    }

    fn services(&self, key: &ProcessKey, refresh: bool) -> Field<ServiceList> {
        if !refresh && let Some(cached) = self.lock_state().services_cache.get(key) {
            return cached;
        }
        if let Err(reason) = verify_process_identity(key) {
            return Field::Unavailable(reason);
        }
        self.counts.services.fetch_add(1, Ordering::Relaxed);
        let result = services::collect_services(key.pid);
        if key.is_verified()
            && let Err(reason) = verify_process_identity(key)
        {
            return Field::Unavailable(reason);
        }
        self.lock_state()
            .services_cache
            .insert(*key, result.clone());
        result
    }

    fn verify_signature(&self, key: &ProcessKey) -> Field<SignatureInfo> {
        let path = match self.resolve_path(key) {
            Field::Available(p) => p,
            Field::Unavailable(reason) => return Field::Unavailable(reason),
        };
        self.counts.signature.fetch_add(1, Ordering::Relaxed);
        if path.is_empty() {
            return Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
        }
        self.cached_signature(&path)
    }
}
