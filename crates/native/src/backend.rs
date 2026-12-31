//! Reactive background sampler, pre-execution cancellable worker, and diagnostics.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use processlens_core::{
    Capabilities, Field, ProcessKey, ProcessRecord, QuickDetail, RoadmapCache, RoadmapMode,
    RoadmapModel, RoadmapOptions, SignatureInfo, SnapshotDiff, SystemInspector, TimestampMs,
    diff_rows,
};

type WakeFn = Arc<dyn Fn() + Send + Sync>;

/// Lock-free runtime telemetry exposed by [`NativeBackend`].
#[derive(Debug, Default)]
pub struct Diagnostics {
    pub repaint_count: AtomicU64,
    pub tick_count: AtomicU64,
    pub poll_count: AtomicU64,
    pub last_sample_duration_us: AtomicU64,
    pub worker_skipped_jobs: AtomicU64,
}

/// Asynchronous result produced by the `processlens-worker` thread.
///
/// Field `r#gen` carries the literal identifier `gen` (`gen` is reserved in Rust 2024).
/// `Roadmap` stays unboxed to match the exact cross-task interface contract; responses
/// are transient and drained every UI frame.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum WorkerResponse {
    Detail {
        r#gen: u64,
        key: ProcessKey,
        result: Result<QuickDetail, String>,
    },
    Roadmap {
        r#gen: u64,
        key: ProcessKey,
        result: Result<RoadmapModel, String>,
    },
    Signature {
        r#gen: u64,
        key: ProcessKey,
        result: Result<Field<SignatureInfo>, String>,
    },
}

/// Coalesced process snapshot update emitted to the UI thread.
#[derive(Debug, Clone)]
pub struct SnapshotUpdate {
    pub seq: u64,
    pub sampled_at_ms: TimestampMs,
    pub monitoring_started_at_ms: TimestampMs,
    pub rows: Arc<Vec<ProcessRecord>>,
    pub diff: SnapshotDiff,
    pub last_error: Option<String>,
}

struct SharedState {
    seq: u64,
    rows: Arc<Vec<ProcessRecord>>,
    last_delivered_rows: Arc<Vec<ProcessRecord>>,
    sampled_at_ms: TimestampMs,
    monitoring_started_at_ms: TimestampMs,
    last_error: Option<String>,
    pending_update: Option<SnapshotUpdate>,
}

struct ControlState {
    interval_ms: Option<u32>,
    paused: bool,
    manual_pending: bool,
    resume_sample_pending: bool,
    stop: bool,
}

enum WorkerJob {
    Detail {
        r#gen: u64,
        key: ProcessKey,
    },
    Roadmap {
        r#gen: u64,
        key: ProcessKey,
        options: RoadmapOptions,
        mode: RoadmapMode,
        refresh: bool,
        sampled_at_ms: TimestampMs,
        monitoring_started_at_ms: TimestampMs,
    },
    Signature {
        r#gen: u64,
        key: ProcessKey,
    },
}

#[derive(Clone)]
struct WorkerContext {
    inspector: Arc<dyn SystemInspector>,
    shared: Arc<Mutex<SharedState>>,
    responses: Arc<Mutex<Vec<WorkerResponse>>>,
    diagnostics: Arc<Diagnostics>,
    wake: WakeFn,
    latest_detail_gen: Arc<AtomicU64>,
    latest_roadmap_gen: Arc<AtomicU64>,
    latest_signature_gen: Arc<AtomicU64>,
    worker_stop: Arc<AtomicBool>,
    worker_done: Arc<(Mutex<bool>, Condvar)>,
}

struct WorkerDoneGuard {
    done: Arc<(Mutex<bool>, Condvar)>,
}

impl Drop for WorkerDoneGuard {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.done;
        let mut finished = lock.lock().unwrap_or_else(|e| e.into_inner());
        *finished = true;
        cvar.notify_all();
    }
}

/// Reactive coordinator owning the `processlens-sampler` and `processlens-worker` threads.
///
/// Locking discipline: no two mutexes are ever held simultaneously, and no mutex is
/// ever held across `SystemInspector` calls, `RoadmapCache::build_or_get`, or `wake()`.
pub struct NativeBackend {
    capabilities: Capabilities,
    diagnostics: Arc<Diagnostics>,
    shared: Arc<Mutex<SharedState>>,
    control: Arc<(Mutex<ControlState>, Condvar)>,
    responses: Arc<Mutex<Vec<WorkerResponse>>>,
    latest_detail_gen: Arc<AtomicU64>,
    latest_roadmap_gen: Arc<AtomicU64>,
    latest_signature_gen: Arc<AtomicU64>,
    worker_tx: Mutex<Option<mpsc::Sender<WorkerJob>>>,
    worker_stop: Arc<AtomicBool>,
    worker_done: Arc<(Mutex<bool>, Condvar)>,
    sampler_handle: Mutex<Option<JoinHandle<()>>>,
    worker_handle: Mutex<Option<JoinHandle<()>>>,
    shutdown_called: AtomicBool,
}

impl NativeBackend {
    /// Performs one baseline sample immediately and spawns the sampler and worker threads.
    ///
    /// Does not invoke `wake` during startup so paused idle sessions stay silent.
    pub fn new(
        inspector: Arc<dyn SystemInspector>,
        initial_interval_ms: Option<u32>,
        start_paused: bool,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let capabilities = inspector.capabilities();
        let diagnostics = Arc::new(Diagnostics::default());
        let started_at_ms = now_unix_ms();

        let sample_start = Instant::now();
        let baseline_result = inspector.sample_processes();
        let baseline_us = duration_to_us(sample_start.elapsed());
        diagnostics.poll_count.fetch_add(1, Ordering::AcqRel);
        diagnostics
            .last_sample_duration_us
            .store(baseline_us, Ordering::Relaxed);

        let (initial_rows, initial_error, initial_diff) = match baseline_result {
            Ok(rows) => {
                let diff = diff_rows(&[], &rows);
                (Arc::new(rows), None, diff)
            }
            Err(err) => (Arc::new(Vec::new()), Some(err), SnapshotDiff::default()),
        };

        let pending_update = Some(SnapshotUpdate {
            seq: 1,
            sampled_at_ms: started_at_ms,
            monitoring_started_at_ms: started_at_ms,
            rows: Arc::clone(&initial_rows),
            diff: initial_diff,
            last_error: initial_error.clone(),
        });

        let shared = Arc::new(Mutex::new(SharedState {
            seq: 1,
            rows: initial_rows,
            last_delivered_rows: Arc::new(Vec::new()),
            sampled_at_ms: started_at_ms,
            monitoring_started_at_ms: started_at_ms,
            last_error: initial_error,
            pending_update,
        }));

        let initial_paused = start_paused || initial_interval_ms.is_none();
        let control = Arc::new((
            Mutex::new(ControlState {
                interval_ms: initial_interval_ms,
                paused: initial_paused,
                manual_pending: false,
                resume_sample_pending: false,
                stop: false,
            }),
            Condvar::new(),
        ));

        let responses = Arc::new(Mutex::new(Vec::new()));
        let latest_detail_gen = Arc::new(AtomicU64::new(0));
        let latest_roadmap_gen = Arc::new(AtomicU64::new(0));
        let latest_signature_gen = Arc::new(AtomicU64::new(0));
        let worker_stop = Arc::new(AtomicBool::new(false));
        let worker_done = Arc::new((Mutex::new(false), Condvar::new()));

        let (tx, rx) = mpsc::channel();

        let sampler_inspector = Arc::clone(&inspector);
        let sampler_shared = Arc::clone(&shared);
        let sampler_control = Arc::clone(&control);
        let sampler_diag = Arc::clone(&diagnostics);
        let sampler_wake = Arc::clone(&wake);
        let sampler_handle = thread::Builder::new()
            .name("processlens-sampler".to_string())
            .spawn(move || {
                sampler_loop(
                    sampler_inspector,
                    sampler_shared,
                    sampler_control,
                    sampler_diag,
                    sampler_wake,
                );
            })
            .expect("failed to spawn processlens-sampler thread");

        let worker_ctx = WorkerContext {
            inspector,
            shared: Arc::clone(&shared),
            responses: Arc::clone(&responses),
            diagnostics: Arc::clone(&diagnostics),
            wake,
            latest_detail_gen: Arc::clone(&latest_detail_gen),
            latest_roadmap_gen: Arc::clone(&latest_roadmap_gen),
            latest_signature_gen: Arc::clone(&latest_signature_gen),
            worker_stop: Arc::clone(&worker_stop),
            worker_done: Arc::clone(&worker_done),
        };
        let worker_handle = thread::Builder::new()
            .name("processlens-worker".to_string())
            .spawn(move || worker_loop(rx, worker_ctx))
            .expect("failed to spawn processlens-worker thread");

        Self {
            capabilities,
            diagnostics,
            shared,
            control,
            responses,
            latest_detail_gen,
            latest_roadmap_gen,
            latest_signature_gen,
            worker_tx: Mutex::new(Some(tx)),
            worker_stop,
            worker_done,
            sampler_handle: Mutex::new(Some(sampler_handle)),
            worker_handle: Mutex::new(Some(worker_handle)),
            shutdown_called: AtomicBool::new(false),
        }
    }

    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }

    pub fn diagnostics(&self) -> &Arc<Diagnostics> {
        &self.diagnostics
    }

    /// Takes the latest coalesced snapshot update, advancing the diff baseline.
    pub fn take_pending_snapshot(&self) -> Option<SnapshotUpdate> {
        let mut st = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let update = st.pending_update.take()?;
        st.last_delivered_rows = Arc::clone(&update.rows);
        Some(update)
    }

    /// Drains all completed worker responses queued since the previous call.
    pub fn drain_worker_responses(&self) -> Vec<WorkerResponse> {
        let mut queue = self.responses.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *queue)
    }

    /// Updates polling interval and pause state and wakes the sampler immediately.
    ///
    /// Resuming from a paused or disabled interval queues one automatic sample, which is
    /// cancelled if monitoring pauses or disables again before the sample starts.
    /// Explicit manual refreshes queued via [`Self::trigger_manual_sample`] are preserved.
    /// Changing the interval while already active does not trigger an extra sample.
    pub fn set_monitoring(&self, interval_ms: Option<u32>, paused: bool) {
        let (lock, cvar) = &*self.control;
        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        let was_inactive = ctrl.paused || ctrl.interval_ms.is_none();
        let will_be_active = !paused && interval_ms.is_some();
        ctrl.interval_ms = interval_ms;
        ctrl.paused = paused;
        if !will_be_active {
            ctrl.resume_sample_pending = false;
        } else if was_inactive && !ctrl.stop {
            ctrl.resume_sample_pending = true;
        }
        cvar.notify_all();
    }

    /// Triggers one immediate sample even while monitoring is paused.
    pub fn trigger_manual_sample(&self) {
        let (lock, cvar) = &*self.control;
        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        if !ctrl.stop {
            ctrl.manual_pending = true;
            cvar.notify_all();
        }
    }

    /// Queues a quick-detail fetch, superseding any earlier queued detail jobs.
    pub fn request_detail(&self, key: ProcessKey) -> u64 {
        self.enqueue_with_gen(&self.latest_detail_gen, |generation| WorkerJob::Detail {
            r#gen: generation,
            key,
        })
    }

    /// Queues a roadmap build/cache lookup, superseding any earlier queued roadmap jobs.
    pub fn request_roadmap(
        &self,
        key: ProcessKey,
        options: RoadmapOptions,
        mode: RoadmapMode,
        refresh: bool,
        sampled_at_ms: TimestampMs,
        monitoring_started_at_ms: TimestampMs,
    ) -> u64 {
        self.enqueue_with_gen(&self.latest_roadmap_gen, |generation| WorkerJob::Roadmap {
            r#gen: generation,
            key,
            options,
            mode,
            refresh,
            sampled_at_ms,
            monitoring_started_at_ms,
        })
    }

    /// Queues a signature verification, superseding any earlier queued signature jobs.
    pub fn request_signature(&self, key: ProcessKey) -> u64 {
        self.enqueue_with_gen(&self.latest_signature_gen, |generation| {
            WorkerJob::Signature {
                r#gen: generation,
                key,
            }
        })
    }

    /// Stops the sampler, disconnects the worker queue, and waits up to `worker_timeout`
    /// for any in-flight worker call before detaching. Idempotent.
    pub fn shutdown(&self, worker_timeout: Duration) {
        if self.shutdown_called.swap(true, Ordering::AcqRel) {
            return;
        }

        // 1. Stop and join sampler.
        {
            let (lock, cvar) = &*self.control;
            let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
            ctrl.stop = true;
            cvar.notify_all();
        }
        if let Some(handle) = self
            .sampler_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = handle.join();
        }

        // 2. Signal worker to exit, drop sender, and wait bounded for completion.
        self.worker_stop.store(true, Ordering::Release);
        {
            let mut tx_slot = self.worker_tx.lock().unwrap_or_else(|e| e.into_inner());
            let _ = tx_slot.take();
        }

        let finished = wait_for_worker_done(&self.worker_done, worker_timeout);
        let worker_handle = self
            .worker_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if finished && let Some(handle) = worker_handle {
            let _ = handle.join();
        }
    }

    fn enqueue_with_gen(&self, slot: &AtomicU64, build: impl FnOnce(u64) -> WorkerJob) -> u64 {
        let tx_guard = self.worker_tx.lock().unwrap_or_else(|e| e.into_inner());
        let generation = slot.fetch_add(1, Ordering::AcqRel) + 1;
        if let Some(tx) = tx_guard.as_ref() {
            let _ = tx.send(build(generation));
        }
        generation
    }
}

impl Drop for NativeBackend {
    fn drop(&mut self) {
        self.shutdown(Duration::from_millis(250));
    }
}

fn wait_for_worker_done(worker_done: &(Mutex<bool>, Condvar), timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let (lock, cvar) = worker_done;
    let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
    while !*done {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        if remaining.is_zero() {
            break;
        }
        let (next_done, wait_res) = cvar
            .wait_timeout(done, remaining)
            .unwrap_or_else(|e| e.into_inner());
        done = next_done;
        if wait_res.timed_out() {
            break;
        }
    }
    *done
}

fn sampler_loop(
    inspector: Arc<dyn SystemInspector>,
    shared: Arc<Mutex<SharedState>>,
    control: Arc<(Mutex<ControlState>, Condvar)>,
    diagnostics: Arc<Diagnostics>,
    wake: WakeFn,
) {
    let (lock, cvar) = &*control;

    loop {
        {
            let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if ctrl.stop {
                    return;
                }
                if ctrl.manual_pending {
                    ctrl.manual_pending = false;
                    ctrl.resume_sample_pending = false;
                    break;
                }
                if ctrl.paused || ctrl.interval_ms.is_none() {
                    ctrl.resume_sample_pending = false;
                    // Zero OS polling while paused.
                    ctrl = cvar.wait(ctrl).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                if ctrl.resume_sample_pending {
                    ctrl.resume_sample_pending = false;
                    break;
                }
                let wait =
                    Duration::from_millis(u64::from(ctrl.interval_ms.unwrap_or(1_000).max(1)));
                let (next_ctrl, timeout) = cvar
                    .wait_timeout(ctrl, wait)
                    .unwrap_or_else(|e| e.into_inner());
                ctrl = next_ctrl;
                if ctrl.stop {
                    return;
                }
                if ctrl.manual_pending {
                    ctrl.manual_pending = false;
                    ctrl.resume_sample_pending = false;
                    break;
                }
                if !ctrl.paused
                    && ctrl.interval_ms.is_some()
                    && (timeout.timed_out() || ctrl.resume_sample_pending)
                {
                    ctrl.resume_sample_pending = false;
                    break;
                }
            }
        }

        let sample_start = Instant::now();
        let sampled_at_ms = now_unix_ms();
        // Never hold any lock across inspector.sample_processes().
        let result = inspector.sample_processes();
        let duration_us = duration_to_us(sample_start.elapsed());
        diagnostics.poll_count.fetch_add(1, Ordering::AcqRel);
        diagnostics
            .last_sample_duration_us
            .store(duration_us, Ordering::Relaxed);

        {
            let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(next_rows) => {
                    let next_rows = Arc::new(next_rows);
                    let diff = diff_rows(&st.last_delivered_rows, &next_rows);
                    st.rows = Arc::clone(&next_rows);
                    st.seq += 1;
                    st.sampled_at_ms = sampled_at_ms;
                    st.last_error = None;
                    st.pending_update = Some(SnapshotUpdate {
                        seq: st.seq,
                        sampled_at_ms,
                        monitoring_started_at_ms: st.monitoring_started_at_ms,
                        rows: next_rows,
                        diff,
                        last_error: None,
                    });
                }
                Err(err_msg) => {
                    let diff = if Arc::ptr_eq(&st.last_delivered_rows, &st.rows) {
                        SnapshotDiff::default()
                    } else {
                        diff_rows(&st.last_delivered_rows, &st.rows)
                    };
                    st.seq += 1;
                    st.last_error = Some(err_msg.clone());
                    st.pending_update = Some(SnapshotUpdate {
                        seq: st.seq,
                        sampled_at_ms: st.sampled_at_ms,
                        monitoring_started_at_ms: st.monitoring_started_at_ms,
                        rows: Arc::clone(&st.rows),
                        diff,
                        last_error: Some(err_msg),
                    });
                }
            }
        }
        diagnostics.tick_count.fetch_add(1, Ordering::AcqRel);

        let should_wake = !lock.lock().unwrap_or_else(|e| e.into_inner()).stop;
        if should_wake {
            wake();
        }
    }
}

fn worker_loop(rx: mpsc::Receiver<WorkerJob>, ctx: WorkerContext) {
    let _done_guard = WorkerDoneGuard {
        done: Arc::clone(&ctx.worker_done),
    };
    let mut roadmap_cache = RoadmapCache::default();

    while let Ok(job) = rx.recv() {
        if ctx.worker_stop.load(Ordering::Acquire) {
            break;
        }

        match job {
            WorkerJob::Detail { r#gen, key } => {
                if r#gen != ctx.latest_detail_gen.load(Ordering::Acquire) {
                    ctx.diagnostics
                        .worker_skipped_jobs
                        .fetch_add(1, Ordering::AcqRel);
                    continue;
                }
                let detail = ctx.inspector.quick_detail(&key);
                if ctx.worker_stop.load(Ordering::Acquire)
                    || r#gen != ctx.latest_detail_gen.load(Ordering::Acquire)
                {
                    continue;
                }
                push_and_wake(
                    &ctx.responses,
                    &ctx.wake,
                    WorkerResponse::Detail {
                        r#gen,
                        key,
                        result: Ok(detail),
                    },
                );
            }
            WorkerJob::Roadmap {
                r#gen,
                key,
                options,
                mode,
                refresh,
                sampled_at_ms,
                monitoring_started_at_ms,
            } => {
                if r#gen != ctx.latest_roadmap_gen.load(Ordering::Acquire) {
                    ctx.diagnostics
                        .worker_skipped_jobs
                        .fetch_add(1, Ordering::AcqRel);
                    continue;
                }
                let records = {
                    let st = ctx.shared.lock().unwrap_or_else(|e| e.into_inner());
                    Arc::clone(&st.rows)
                };
                let result = roadmap_cache
                    .build_or_get(
                        ctx.inspector.as_ref(),
                        &records,
                        &key,
                        options,
                        mode,
                        sampled_at_ms,
                        monitoring_started_at_ms,
                        refresh,
                    )
                    .map_err(|err| err.to_string());
                if ctx.worker_stop.load(Ordering::Acquire)
                    || r#gen != ctx.latest_roadmap_gen.load(Ordering::Acquire)
                {
                    continue;
                }
                push_and_wake(
                    &ctx.responses,
                    &ctx.wake,
                    WorkerResponse::Roadmap { r#gen, key, result },
                );
            }
            WorkerJob::Signature { r#gen, key } => {
                if r#gen != ctx.latest_signature_gen.load(Ordering::Acquire) {
                    ctx.diagnostics
                        .worker_skipped_jobs
                        .fetch_add(1, Ordering::AcqRel);
                    continue;
                }
                let sig = ctx.inspector.verify_signature(&key);
                if ctx.worker_stop.load(Ordering::Acquire)
                    || r#gen != ctx.latest_signature_gen.load(Ordering::Acquire)
                {
                    continue;
                }
                push_and_wake(
                    &ctx.responses,
                    &ctx.wake,
                    WorkerResponse::Signature {
                        r#gen,
                        key,
                        result: Ok(sig),
                    },
                );
            }
        }
    }
}

fn push_and_wake(responses: &Mutex<Vec<WorkerResponse>>, wake: &WakeFn, response: WorkerResponse) {
    {
        let mut queue = responses.lock().unwrap_or_else(|e| e.into_inner());
        queue.push(response);
    }
    wake();
}

fn duration_to_us(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

fn now_unix_ms() -> TimestampMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Condvar, Mutex, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    use processlens_core::{
        AccessStatus, Capabilities, ElevationLevel, EndpointList, Field, ModuleList, ProcessKey,
        ProcessRecord, QuickDetail, RoadmapMode, RoadmapOptions, ServiceList, SignatureInfo,
        SignatureStatus, SystemInspector, UnavailableReason,
    };

    use super::*;

    fn sample_key(pid: u32) -> ProcessKey {
        ProcessKey {
            pid,
            creation_time_ms: Some(1_000 + i64::from(pid)),
        }
    }

    fn make_record(pid: u32, cpu: f32) -> ProcessRecord {
        ProcessRecord {
            key: sample_key(pid),
            ppid: 4,
            name: format!("proc-{pid}.exe"),
            image_path: Field::Available(format!("C:\\Test\\proc-{pid}.exe")),
            private_working_set_bytes: Field::Available(8 * 1024 * 1024),
            working_set_bytes: Field::Available(16 * 1024 * 1024),
            cpu_percent: Field::Available(cpu),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 4,
        }
    }

    struct StubInspector {
        poll_calls: AtomicU64,
        cpu_step: AtomicU64,
        detail_started_tx: Mutex<Option<mpsc::Sender<u32>>>,
        detail_delay_first: AtomicBool,
        executed_detail_pids: Mutex<Vec<u32>>,
        sig_started_tx: Mutex<Option<mpsc::Sender<u32>>>,
        sig_gate: Arc<(Mutex<bool>, Condvar)>,
        block_next_sample: AtomicBool,
        sample_started_tx: Mutex<Option<mpsc::Sender<()>>>,
        sample_gate: Arc<(Mutex<bool>, Condvar)>,
        extra_pid: AtomicU64,
    }

    impl StubInspector {
        fn new() -> Self {
            Self {
                poll_calls: AtomicU64::new(0),
                cpu_step: AtomicU64::new(0),
                detail_started_tx: Mutex::new(None),
                detail_delay_first: AtomicBool::new(false),
                executed_detail_pids: Mutex::new(Vec::new()),
                sig_started_tx: Mutex::new(None),
                sig_gate: Arc::new((Mutex::new(true), Condvar::new())),
                block_next_sample: AtomicBool::new(false),
                sample_started_tx: Mutex::new(None),
                sample_gate: Arc::new((Mutex::new(true), Condvar::new())),
                extra_pid: AtomicU64::new(0),
            }
        }
    }

    impl SystemInspector for StubInspector {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                platform: "stub".to_string(),
                is_elevated: false,
                class60_enabled: false,
                signature_cache_only: true,
            }
        }

        fn sample_processes(&self) -> Result<Vec<ProcessRecord>, String> {
            self.poll_calls.fetch_add(1, Ordering::AcqRel);
            if self.block_next_sample.swap(false, Ordering::AcqRel) {
                if let Some(tx) = self
                    .sample_started_tx
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    let _ = tx.send(());
                }
                let (lock, cvar) = &*self.sample_gate;
                let mut open = lock.lock().unwrap_or_else(|e| e.into_inner());
                while !*open {
                    open = cvar.wait(open).unwrap_or_else(|e| e.into_inner());
                }
            }
            let step = self.cpu_step.fetch_add(1, Ordering::AcqRel);
            let mut rows = vec![make_record(100, step as f32)];
            let extra = self.extra_pid.load(Ordering::Acquire);
            if extra != 0 {
                rows.push(make_record(extra as u32, 1.5));
            }
            Ok(rows)
        }

        fn quick_detail(&self, key: &ProcessKey) -> QuickDetail {
            if let Some(tx) = self
                .detail_started_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                let _ = tx.send(key.pid);
            }
            if self.detail_delay_first.swap(false, Ordering::AcqRel) {
                thread::sleep(Duration::from_millis(80));
            }
            self.executed_detail_pids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(key.pid);
            QuickDetail {
                key: *key,
                observed_at_ms: 20_000,
                image_path: Field::Available(format!("C:\\Test\\proc-{}.exe", key.pid)),
                command_line: Field::Unavailable(UnavailableReason::AccessDenied),
                user: Field::Unavailable(UnavailableReason::AccessDenied),
                session_id: Field::Available(1),
                elevation: Field::Available(ElevationLevel::Standard),
                parent_link: None,
                signature: None,
                file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
                working_set_bytes: Field::Available(16 * 1024 * 1024),
                private_working_set_bytes: Field::Available(8 * 1024 * 1024),
                commit_bytes: Field::Unavailable(UnavailableReason::AccessDenied),
            }
        }

        fn modules(&self, _key: &ProcessKey, _refresh: bool) -> Field<ModuleList> {
            Field::Unavailable(UnavailableReason::AccessDenied)
        }

        fn network_endpoints(&self, _key: &ProcessKey, _refresh: bool) -> Field<EndpointList> {
            Field::Unavailable(UnavailableReason::AccessDenied)
        }

        fn services(&self, _key: &ProcessKey, _refresh: bool) -> Field<ServiceList> {
            Field::Unavailable(UnavailableReason::AccessDenied)
        }

        fn verify_signature(&self, _key: &ProcessKey) -> Field<SignatureInfo> {
            if let Some(tx) = self
                .sig_started_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                let _ = tx.send(1);
            }
            let (lock, cvar) = &*self.sig_gate;
            let mut open = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !*open {
                open = cvar.wait(open).unwrap_or_else(|e| e.into_inner());
            }
            Field::Available(SignatureInfo {
                status: SignatureStatus::EmbeddedVerified,
                signer: Field::Available("Stub Signer".to_string()),
                subject: None,
                issuer: None,
                checked_at_ms: 20_000,
                cache_only: true,
                note: "stub".to_string(),
                technical_code: None,
            })
        }
    }

    #[test]
    fn sampler_paused_performs_zero_polls() {
        let inspector = Arc::new(StubInspector::new());
        let wake_count = Arc::new(AtomicU64::new(0));
        let wake_ref = Arc::clone(&wake_count);
        let backend = NativeBackend::new(
            inspector.clone(),
            Some(50),
            true,
            Arc::new(move || {
                wake_ref.fetch_add(1, Ordering::Relaxed);
            }),
        );

        thread::sleep(Duration::from_millis(150));

        assert_eq!(backend.diagnostics().poll_count.load(Ordering::Acquire), 1);
        assert_eq!(inspector.poll_calls.load(Ordering::Acquire), 1);
        assert_eq!(wake_count.load(Ordering::Acquire), 0);

        let baseline = backend
            .take_pending_snapshot()
            .expect("baseline snapshot should be ready");
        assert_eq!(baseline.seq, 1);
        assert_eq!(baseline.rows.len(), 1);
        assert!(backend.take_pending_snapshot().is_none());

        backend.shutdown(Duration::from_millis(100));
    }

    #[test]
    fn sampler_resumes_and_coalesces_ticks() {
        let inspector = Arc::new(StubInspector::new());
        let wake_count = Arc::new(AtomicU64::new(0));
        let wake_ref = Arc::clone(&wake_count);
        let backend = NativeBackend::new(
            inspector.clone(),
            Some(50),
            true,
            Arc::new(move || {
                wake_ref.fetch_add(1, Ordering::AcqRel);
            }),
        );

        // Consume baseline (seq 1, cpu 0.0, pid 100 only).
        let baseline = backend.take_pending_snapshot().expect("baseline");
        assert_eq!(baseline.seq, 1);

        // Queue a new process that will appear across multiple coalesced ticks.
        inspector.extra_pid.store(200, Ordering::Release);
        backend.set_monitoring(Some(50), false);

        let deadline = Instant::now() + Duration::from_secs(2);
        while backend.diagnostics().tick_count.load(Ordering::Acquire) < 3 {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for at least 3 sampler ticks"
            );
            thread::sleep(Duration::from_millis(10));
        }

        // Pause and wait until any in-flight tick has finished updating shared state and waking.
        backend.set_monitoring(Some(50), true);
        thread::sleep(Duration::from_millis(20));
        let settle_deadline = Instant::now() + Duration::from_secs(1);
        let (ticks, polls, wakes) = loop {
            let p1 = backend.diagnostics().poll_count.load(Ordering::Acquire);
            let t = backend.diagnostics().tick_count.load(Ordering::Acquire);
            let w = wake_count.load(Ordering::Acquire);
            let p2 = backend.diagnostics().poll_count.load(Ordering::Acquire);
            if t >= 3 && p1 == p2 && p1 == 1 + t && w >= t {
                break (t, p1, w);
            }
            assert!(
                Instant::now() < settle_deadline,
                "timed out waiting for paused sampler to settle (p1={p1}, p2={p2}, t={t}, w={w})"
            );
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(polls, 1 + ticks);
        assert!(wakes >= 3);

        let coalesced = backend
            .take_pending_snapshot()
            .expect("coalesced snapshot should be present");
        assert_eq!(coalesced.seq, 1 + ticks);
        assert_eq!(coalesced.rows.len(), 2);
        assert_eq!(coalesced.diff.added.len(), 1);
        assert_eq!(coalesced.diff.added[0].key.pid, 200);
        assert!(backend.take_pending_snapshot().is_none());

        // Manual sample works even while paused; wait on tick_count (published after pending_update).
        let wakes_before = wakes;
        backend.trigger_manual_sample();
        let manual_deadline = Instant::now() + Duration::from_secs(1);
        while backend.diagnostics().tick_count.load(Ordering::Acquire) < ticks + 1 {
            assert!(
                Instant::now() < manual_deadline,
                "timed out waiting for manual sample tick"
            );
            thread::sleep(Duration::from_millis(5));
        }
        let manual = backend
            .take_pending_snapshot()
            .expect("manual sample snapshot");
        assert_eq!(manual.seq, coalesced.seq + 1);
        while wake_count.load(Ordering::Acquire) <= wakes_before {
            assert!(
                Instant::now() < manual_deadline,
                "timed out waiting for manual sample wake"
            );
            thread::sleep(Duration::from_millis(5));
        }

        backend.shutdown(Duration::from_millis(100));
    }

    #[test]
    fn worker_skips_superseded_jobs_before_execution_and_exits_bounded() {
        let inspector = Arc::new(StubInspector::new());
        let (first_started_tx, first_started_rx) = mpsc::channel();
        *inspector
            .detail_started_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(first_started_tx);
        inspector.detail_delay_first.store(true, Ordering::Release);

        let backend = NativeBackend::new(inspector.clone(), None, true, Arc::new(|| {}));

        // Queue #1 and wait until worker enters quick_detail (where it blocks 80 ms).
        let _gen1 = backend.request_detail(sample_key(1));
        first_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("first detail job should start");

        // Queue jobs #2..=#20 while job #1 is blocked.
        let mut last_gen = 0;
        for pid in 2..=20 {
            last_gen = backend.request_detail(sample_key(pid));
        }

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut saw_last = false;
        while !saw_last {
            for resp in backend.drain_worker_responses() {
                if let WorkerResponse::Detail { r#gen, key, result } = resp
                    && r#gen == last_gen
                {
                    assert_eq!(key.pid, 20);
                    assert!(result.is_ok());
                    saw_last = true;
                }
            }
            if !saw_last {
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for 20th detail response"
                );
                thread::sleep(Duration::from_millis(5));
            }
        }

        let skipped = backend
            .diagnostics()
            .worker_skipped_jobs
            .load(Ordering::Acquire);
        assert!(
            skipped >= 15,
            "expected worker_skipped_jobs >= 15, got {skipped}"
        );
        let executed = inspector
            .executed_detail_pids
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        assert!(executed.contains(&1), "first job should have executed");
        assert!(executed.contains(&20), "20th job should have executed");

        // Part B: blocked slow signature verification must not stall bounded shutdown.
        let (sig_started_tx, sig_started_rx) = mpsc::channel();
        *inspector
            .sig_started_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(sig_started_tx);
        *inspector
            .sig_gate
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = false;

        let _sig_gen = backend.request_signature(sample_key(100));
        sig_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("signature job should enter blocking call");

        let shutdown_start = Instant::now();
        backend.shutdown(Duration::from_millis(50));
        let shutdown_elapsed = shutdown_start.elapsed();
        assert!(
            shutdown_elapsed < Duration::from_millis(200),
            "shutdown should return bounded near 50 ms, took {shutdown_elapsed:?}"
        );

        // Unblock detached thread so it exits cleanly before process teardown.
        {
            let (lock, cvar) = &*inspector.sig_gate;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cvar.notify_all();
        }
    }

    #[test]
    fn worker_roadmap_signature_and_nonblocking_sample() {
        let inspector = Arc::new(StubInspector::new());
        let backend = NativeBackend::new(inspector.clone(), None, true, Arc::new(|| {}));
        assert_eq!(backend.capabilities().platform, "stub");

        // Block the next manual sample and confirm take_pending_snapshot does not deadlock/block.
        let (sample_started_tx, sample_started_rx) = mpsc::channel();
        *inspector
            .sample_started_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(sample_started_tx);
        *inspector
            .sample_gate
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = false;
        inspector.block_next_sample.store(true, Ordering::Release);

        backend.trigger_manual_sample();
        sample_started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("manual sample should be inside sample_processes()");

        let t0 = Instant::now();
        let baseline = backend.take_pending_snapshot();
        assert!(
            t0.elapsed() < Duration::from_millis(50),
            "shared lock must not be held across sample_processes()"
        );
        assert!(baseline.is_some());

        // Release blocked sample and wait for it.
        {
            let (lock, cvar) = &*inspector.sample_gate;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cvar.notify_all();
        }
        let sample_deadline = Instant::now() + Duration::from_secs(1);
        while backend.diagnostics().tick_count.load(Ordering::Acquire) < 1 {
            assert!(Instant::now() < sample_deadline);
            thread::sleep(Duration::from_millis(5));
        }

        // Queue roadmap (valid + missing) and signature independently.
        let rm_gen = backend.request_roadmap(
            sample_key(100),
            RoadmapOptions::default(),
            RoadmapMode::Live,
            false,
            20_000,
            10_000,
        );
        let sig_gen = backend.request_signature(sample_key(100));

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut got_rm = false;
        let mut got_sig = false;
        while !(got_rm && got_sig) {
            for resp in backend.drain_worker_responses() {
                match resp {
                    WorkerResponse::Roadmap { r#gen, key, result } if r#gen == rm_gen => {
                        assert_eq!(key.pid, 100);
                        assert!(
                            result.expect("roadmap build should succeed").focus.pid == Some(100)
                        );
                        got_rm = true;
                    }
                    WorkerResponse::Signature { r#gen, key, result } if r#gen == sig_gen => {
                        assert_eq!(key.pid, 100);
                        assert!(matches!(result, Ok(Field::Available(_))));
                        got_sig = true;
                    }
                    _ => {}
                }
            }
            if !(got_rm && got_sig) {
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for roadmap/signature"
                );
                thread::sleep(Duration::from_millis(5));
            }
        }

        let missing_gen = backend.request_roadmap(
            sample_key(999),
            RoadmapOptions::default(),
            RoadmapMode::Live,
            false,
            20_000,
            10_000,
        );
        let miss_deadline = Instant::now() + Duration::from_secs(1);
        let mut got_err = false;
        while !got_err {
            for resp in backend.drain_worker_responses() {
                if let WorkerResponse::Roadmap { r#gen, result, .. } = resp
                    && r#gen == missing_gen
                {
                    assert!(result.is_err());
                    got_err = true;
                }
            }
            if !got_err {
                assert!(Instant::now() < miss_deadline);
                thread::sleep(Duration::from_millis(5));
            }
        }

        backend.shutdown(Duration::from_millis(100));
    }

    #[test]
    fn sampler_samples_immediately_on_resume_with_long_interval() {
        let inspector = Arc::new(StubInspector::new());
        let wake_count = Arc::new(AtomicU64::new(0));
        let wake_ref = Arc::clone(&wake_count);
        let backend = NativeBackend::new(
            inspector.clone(),
            Some(10_000),
            true,
            Arc::new(move || {
                wake_ref.fetch_add(1, Ordering::AcqRel);
            }),
        );

        let baseline = backend.take_pending_snapshot().expect("baseline");
        assert_eq!(baseline.seq, 1);
        assert_eq!(baseline.rows.len(), 1);
        assert_eq!(backend.diagnostics().tick_count.load(Ordering::Acquire), 0);

        // Mutate mock inspector and resume with a 10s interval.
        inspector.extra_pid.store(300, Ordering::Release);
        let resumed_at = Instant::now();
        backend.set_monitoring(Some(10_000), false);

        let deadline = resumed_at + Duration::from_secs(1);
        while backend.diagnostics().tick_count.load(Ordering::Acquire) < 1 {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for immediate resume sample with 10s interval"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!(resumed_at.elapsed() < Duration::from_secs(1));

        let resumed = backend
            .take_pending_snapshot()
            .expect("immediate resume snapshot");
        assert_eq!(resumed.seq, 2);
        assert_eq!(resumed.rows.len(), 2);
        assert_eq!(resumed.diff.added[0].key.pid, 300);

        // Confirm no immediate burst of extra ticks occurs during the 10s wait.
        thread::sleep(Duration::from_millis(150));
        assert_eq!(backend.diagnostics().tick_count.load(Ordering::Acquire), 1);
        assert_eq!(backend.diagnostics().poll_count.load(Ordering::Acquire), 2);

        backend.shutdown(Duration::from_millis(100));
    }

    #[test]
    fn sampler_interval_change_while_running_does_not_force_extra_sample() {
        let inspector = Arc::new(StubInspector::new());
        let backend = NativeBackend::new(inspector, Some(10_000), false, Arc::new(|| {}));

        assert_eq!(backend.diagnostics().poll_count.load(Ordering::Acquire), 1);
        assert_eq!(backend.diagnostics().tick_count.load(Ordering::Acquire), 0);

        // Changing interval while already active must not queue a manual sample.
        backend.set_monitoring(Some(5_000), false);
        thread::sleep(Duration::from_millis(150));
        assert_eq!(backend.diagnostics().poll_count.load(Ordering::Acquire), 1);
        assert_eq!(backend.diagnostics().tick_count.load(Ordering::Acquire), 0);

        backend.shutdown(Duration::from_millis(100));
    }

    #[test]
    fn sampler_cancels_pending_resume_sample_when_paused_while_preserving_manual_refresh() {
        let inspector = Arc::new(StubInspector::new());
        let backend = NativeBackend::new(inspector.clone(), Some(10_000), true, Arc::new(|| {}));
        let _ = backend.take_pending_snapshot().expect("baseline");

        // Close the sample gate so the sampler blocks deterministically inside sample_processes().
        {
            let (lock, _) = &*inspector.sample_gate;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = false;
        }
        let (started_tx, started_rx) = mpsc::channel();
        *inspector
            .sample_started_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(started_tx);
        inspector.block_next_sample.store(true, Ordering::Release);

        // Trigger one explicit manual refresh and wait until the sampler is blocked inside it.
        backend.trigger_manual_sample();
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("sampler should enter blocked manual sample");

        // While the sampler is busy, resume (queues automatic resume sample) then pause (must cancel it).
        backend.set_monitoring(Some(10_000), false);
        {
            let (lock, _) = &*backend.control;
            let ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
            assert!(ctrl.resume_sample_pending);
            assert!(!ctrl.manual_pending);
        }
        backend.set_monitoring(Some(10_000), true);
        {
            let (lock, _) = &*backend.control;
            let ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
            assert!(
                !ctrl.resume_sample_pending,
                "pausing must cancel any pending automatic resume sample"
            );
        }

        // Release gate and confirm only the 1 manual sample runs (no trailing automatic resume sample).
        {
            let (lock, cvar) = &*inspector.sample_gate;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cvar.notify_all();
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        while backend.diagnostics().tick_count.load(Ordering::Acquire) < 1 {
            assert!(Instant::now() < deadline, "manual sample did not finish");
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(150));
        assert_eq!(backend.diagnostics().tick_count.load(Ordering::Acquire), 1);
        assert_eq!(backend.diagnostics().poll_count.load(Ordering::Acquire), 2);

        // Now verify an explicit manual refresh queued while paused is preserved across re-pausing.
        {
            let (lock, _) = &*inspector.sample_gate;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = false;
        }
        let (started_tx2, started_rx2) = mpsc::channel();
        *inspector
            .sample_started_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(started_tx2);
        inspector.block_next_sample.store(true, Ordering::Release);

        backend.trigger_manual_sample();
        backend.set_monitoring(Some(10_000), true);
        started_rx2
            .recv_timeout(Duration::from_secs(1))
            .expect("explicit manual refresh must survive set_monitoring(..., true)");
        {
            let (lock, cvar) = &*inspector.sample_gate;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cvar.notify_all();
        }
        let deadline2 = Instant::now() + Duration::from_secs(1);
        while backend.diagnostics().tick_count.load(Ordering::Acquire) < 2 {
            assert!(
                Instant::now() < deadline2,
                "second manual sample did not finish"
            );
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(150));
        assert_eq!(backend.diagnostics().tick_count.load(Ordering::Acquire), 2);
        assert_eq!(backend.diagnostics().poll_count.load(Ordering::Acquire), 3);

        backend.shutdown(Duration::from_millis(100));
    }
}
