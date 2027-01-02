//! Bounded, session-only process lifecycle history log.
//!
//! Tracks observed process appearances, exits, PID reuses, and topology changes
//! across consecutive polling diffs while suppressing the initial launch baseline.
//! All timestamps are explicitly polling-tick **observation times**, not exact OS
//! kernel process-creation/termination event times.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::availability::{Field, TimestampMs, UnavailableReason};
use crate::identity::{AccessStatus, ProcessKey, ProcessRecord, SnapshotDiff};
use crate::settings::{SensitiveKind, mask_sensitive};

/// Maximum number of history events retained in memory for the active session.
pub const MAX_HISTORY_EVENTS: usize = 1_000;

/// Non-exclusive category flags attached to a [`ProcessHistoryEvent`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HistoryEventFlags {
    pub appeared: bool,
    pub exited: bool,
    pub pid_reused: bool,
    pub topology_changed: bool,
}

impl HistoryEventFlags {
    /// Returns `true` when this event matches the requested [`HistoryFilter`].
    pub fn matches_filter(self, filter: HistoryFilter) -> bool {
        match filter {
            HistoryFilter::All => true,
            HistoryFilter::Appeared => self.appeared,
            HistoryFilter::Exited => self.exited,
            HistoryFilter::PidReused => self.pid_reused,
            HistoryFilter::Topology => self.topology_changed,
        }
    }
}

/// Event category filter for the Process History view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HistoryFilter {
    #[default]
    All,
    Appeared,
    Exited,
    PidReused,
    Topology,
}

impl HistoryFilter {
    /// Ordered list of all filter tabs rendered in the History toolbar.
    pub const ALL: &'static [HistoryFilter] = &[
        HistoryFilter::All,
        HistoryFilter::Appeared,
        HistoryFilter::Exited,
        HistoryFilter::PidReused,
        HistoryFilter::Topology,
    ];

    /// Short display label for filter chips.
    pub const fn label(self) -> &'static str {
        match self {
            HistoryFilter::All => "All",
            HistoryFilter::Appeared => "Appeared",
            HistoryFilter::Exited => "Exited",
            HistoryFilter::PidReused => "PID reused",
            HistoryFilter::Topology => "Topology",
        }
    }
}

/// Single observed process lifecycle or topology event.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessHistoryEvent {
    /// Monotonic 1-based sequence number across the app run.
    pub seq: u64,
    /// Polling-tick timestamp when this change was observed (not a kernel event time).
    pub observed_at_ms: TimestampMs,
    /// New/live process key for appeared/topology/PID-reuse events, or exited key for exits.
    pub key: ProcessKey,
    /// Prior lifetime key for PID-reuse events, or prior key for topology changes.
    pub previous_key: Option<ProcessKey>,
    pub ppid: u32,
    pub name: String,
    pub previous_name: Option<String>,
    pub flags: HistoryEventFlags,
    /// Live snapshot row for appeared/topology/PID-reuse events, or the last-observed row
    /// prior to disappearance for exited events.
    pub last_record: ProcessRecord,
    /// Previous lifetime row (for PID reuse) or pre-change row (for topology changes).
    pub previous_record: Option<ProcessRecord>,
    /// Concise human-readable description of what was observed.
    pub summary_note: String,
    /// `true` when creation-time identity verification was available for this event.
    pub identity_verified: bool,
}

/// Bounded in-memory ring log of observed [`ProcessHistoryEvent`]s.
#[derive(Debug, Clone, Default)]
pub struct ProcessEventLog {
    baseline_initialized: bool,
    session_started_at_ms: Option<TimestampMs>,
    next_seq: u64,
    total_recorded: u64,
    dropped_count: u64,
    events: VecDeque<ProcessHistoryEvent>,
}

impl ProcessEventLog {
    /// Creates an empty log awaiting the initial launch baseline snapshot.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_baseline_initialized(&self) -> bool {
        self.baseline_initialized
    }

    pub fn session_started_at_ms(&self) -> Option<TimestampMs> {
        self.session_started_at_ms
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Total events recorded since launch or the last [`Self::clear`] / [`Self::reset_session`].
    pub fn total_recorded(&self) -> u64 {
        self.total_recorded
    }

    /// Number of oldest events evicted because the log exceeded [`MAX_HISTORY_EVENTS`].
    pub fn dropped_count(&self) -> u64 {
        self.dropped_count
    }

    /// Chronological ring buffer (oldest at front, newest at back).
    pub fn events(&self) -> &VecDeque<ProcessHistoryEvent> {
        &self.events
    }

    /// Clones buffered events in newest-first order (for freezing the displayed feed).
    pub fn snapshot_newest_first(&self) -> Vec<ProcessHistoryEvent> {
        self.events.iter().rev().cloned().collect()
    }

    /// Looks up a buffered event by its monotonic sequence ID.
    pub fn get(&self, seq: u64) -> Option<&ProcessHistoryEvent> {
        self.events.iter().find(|ev| ev.seq == seq)
    }

    /// Ingests one snapshot diff computed against `prev_records`.
    ///
    /// On the very first call, records `observed_at_ms` as the session baseline without
    /// emitting events so processes already running at launch do not flood history.
    ///
    /// Returns the number of events recorded from this diff.
    pub fn ingest_diff(
        &mut self,
        diff: &SnapshotDiff,
        prev_records: &BTreeMap<String, ProcessRecord>,
        observed_at_ms: TimestampMs,
    ) -> usize {
        if !self.baseline_initialized {
            self.baseline_initialized = true;
            self.session_started_at_ms = Some(observed_at_ms);
            return 0;
        }

        let mut recorded = 0usize;

        // Index verified removed rows by PID for same-tick PID-reuse pairing.
        let mut removed_by_pid: HashMap<u32, Vec<usize>> = HashMap::new();
        for (idx, rem) in diff.removed.iter().enumerate() {
            if rem.key.is_verified() {
                removed_by_pid.entry(rem.key.pid).or_default().push(idx);
            }
        }
        let mut consumed_removed = vec![false; diff.removed.len()];

        // 1. Pair same-tick PID reuse and record unpaired additions.
        for add in &diff.added {
            let add_verified = add.key.is_verified();
            let paired_rem_idx = if add_verified {
                removed_by_pid.get_mut(&add.key.pid).and_then(|indices| {
                    let pos = indices
                        .iter()
                        .position(|&idx| diff.removed[idx].key != add.key)?;
                    Some(indices.remove(pos))
                })
            } else {
                None
            };

            if let Some(rem_idx) = paired_rem_idx {
                consumed_removed[rem_idx] = true;
                let rem = &diff.removed[rem_idx];
                let prev_rec = prev_records.get(&rem.id).cloned();
                let note = format!("PID reused ({} \u{2192} {})", rem.name, add.name);
                self.push_event(ProcessHistoryEvent {
                    seq: 0,
                    observed_at_ms,
                    key: add.key,
                    previous_key: Some(rem.key),
                    ppid: add.ppid,
                    name: add.name.clone(),
                    previous_name: Some(rem.name.clone()),
                    flags: HistoryEventFlags {
                        appeared: true,
                        exited: true,
                        pid_reused: true,
                        topology_changed: true,
                    },
                    last_record: add.clone(),
                    previous_record: prev_rec,
                    summary_note: note,
                    identity_verified: true,
                });
                recorded += 1;
                continue;
            }

            // Cross-tick PID reuse: check the most recent standalone exit for the same PID.
            let prior_exit = if add_verified {
                self.events
                    .iter()
                    .rev()
                    .find(|ev| {
                        ev.key.pid == add.key.pid
                            && ev.flags.exited
                            && !ev.flags.appeared
                            && ev.key.is_verified()
                    })
                    .filter(|ev| ev.key != add.key)
                    .map(|ev| (ev.key, ev.name.clone(), ev.last_record.clone()))
            } else {
                None
            };

            if let Some((prev_key, prev_name, prev_rec)) = prior_exit {
                let note = format!("PID reused after exit ({prev_name} \u{2192} {})", add.name);
                self.push_event(ProcessHistoryEvent {
                    seq: 0,
                    observed_at_ms,
                    key: add.key,
                    previous_key: Some(prev_key),
                    ppid: add.ppid,
                    name: add.name.clone(),
                    previous_name: Some(prev_name),
                    flags: HistoryEventFlags {
                        appeared: true,
                        exited: false,
                        pid_reused: true,
                        topology_changed: false,
                    },
                    last_record: add.clone(),
                    previous_record: Some(prev_rec),
                    summary_note: note,
                    identity_verified: add.identity_verified,
                });
            } else {
                let note = if add_verified {
                    "Observed appearing".to_string()
                } else {
                    "Observed appearing (unverified identity)".to_string()
                };
                self.push_event(ProcessHistoryEvent {
                    seq: 0,
                    observed_at_ms,
                    key: add.key,
                    previous_key: None,
                    ppid: add.ppid,
                    name: add.name.clone(),
                    previous_name: None,
                    flags: HistoryEventFlags {
                        appeared: true,
                        ..Default::default()
                    },
                    last_record: add.clone(),
                    previous_record: None,
                    summary_note: note,
                    identity_verified: add_verified && add.identity_verified,
                });
            }
            recorded += 1;
        }

        // 2. Unpaired removals retain the last-observed metrics from `prev_records`.
        for (idx, rem) in diff.removed.iter().enumerate() {
            if consumed_removed[idx] {
                continue;
            }
            let last_record = prev_records
                .get(&rem.id)
                .cloned()
                .unwrap_or_else(|| ProcessRecord {
                    key: rem.key,
                    ppid: 0,
                    name: rem.name.clone(),
                    image_path: Field::Unavailable(UnavailableReason::ProcessExited),
                    private_working_set_bytes: Field::Unavailable(UnavailableReason::ProcessExited),
                    working_set_bytes: Field::Unavailable(UnavailableReason::ProcessExited),
                    cpu_percent: Field::Unavailable(UnavailableReason::ProcessExited),
                    access: AccessStatus::ExitedDuringEnumeration,
                    identity_verified: rem.key.is_verified(),
                    thread_count: 0,
                });
            let rem_verified = rem.key.is_verified();
            let note = if rem_verified {
                "Observed exiting".to_string()
            } else {
                "Observed exiting (unverified identity)".to_string()
            };
            self.push_event(ProcessHistoryEvent {
                seq: 0,
                observed_at_ms,
                key: rem.key,
                previous_key: None,
                ppid: last_record.ppid,
                name: last_record.name.clone(),
                previous_name: None,
                flags: HistoryEventFlags {
                    exited: true,
                    ..Default::default()
                },
                last_record,
                previous_record: None,
                summary_note: note,
                identity_verified: rem_verified,
            });
            recorded += 1;
        }

        // 3. Topology updates retain pre-change record and describe concrete deltas.
        for rec in &diff.topology_changed {
            let prev = prev_records.get(&rec.key.id()).cloned();
            let note = describe_topology_change(prev.as_ref(), rec);
            let prev_name = prev
                .as_ref()
                .and_then(|p| (p.name != rec.name).then(|| p.name.clone()));
            let prev_key = prev.as_ref().map(|p| p.key);
            self.push_event(ProcessHistoryEvent {
                seq: 0,
                observed_at_ms,
                key: rec.key,
                previous_key: prev_key,
                ppid: rec.ppid,
                name: rec.name.clone(),
                previous_name: prev_name,
                flags: HistoryEventFlags {
                    topology_changed: true,
                    ..Default::default()
                },
                last_record: rec.clone(),
                previous_record: prev,
                summary_note: note,
                identity_verified: rec.key.is_verified() && rec.identity_verified,
            });
            recorded += 1;
        }

        recorded
    }

    /// Clears recorded events and counters while keeping `baseline_initialized` intact
    /// so currently running processes do not re-flood history on the next polling tick.
    ///
    /// `next_seq` stays monotonic so stale UI selections never collide with fresh events.
    pub fn clear(&mut self, reset_at_ms: Option<TimestampMs>) {
        self.events.clear();
        self.total_recorded = 0;
        self.dropped_count = 0;
        if reset_at_ms.is_some() {
            self.session_started_at_ms = reset_at_ms;
        }
    }

    /// Fully resets the log to its pre-baseline state (used for session reset/tests).
    pub fn reset_session(&mut self) {
        self.baseline_initialized = false;
        self.session_started_at_ms = None;
        self.total_recorded = 0;
        self.dropped_count = 0;
        self.events.clear();
    }

    fn push_event(&mut self, mut event: ProcessHistoryEvent) {
        self.next_seq = self.next_seq.saturating_add(1);
        self.total_recorded = self.total_recorded.saturating_add(1);
        event.seq = self.next_seq;
        if self.events.len() >= MAX_HISTORY_EVENTS {
            self.events.pop_front();
            self.dropped_count = self.dropped_count.saturating_add(1);
        }
        self.events.push_back(event);
    }
}

fn describe_topology_change(prev: Option<&ProcessRecord>, next: &ProcessRecord) -> String {
    let Some(prev) = prev else {
        return "Topology updated".to_string();
    };
    let mut parts = Vec::new();
    if prev.ppid != next.ppid {
        parts.push(format!("PPID {} \u{2192} {}", prev.ppid, next.ppid));
    }
    if prev.name != next.name {
        parts.push(format!("name {} \u{2192} {}", prev.name, next.name));
    }
    if prev.access != next.access {
        parts.push("access changed".to_string());
    }
    if prev.identity_verified != next.identity_verified {
        parts.push(if next.identity_verified {
            "identity verified".to_string()
        } else {
            "identity unverified".to_string()
        });
    }
    if prev.image_path != next.image_path {
        parts.push("image path updated".to_string());
    }
    if parts.is_empty() {
        "Topology updated".to_string()
    } else {
        parts.join("; ")
    }
}

/// Filters history events by category flag and case-insensitive search query.
///
/// Masked image paths are used when `hide_sensitive` is enabled so hidden usernames
/// cannot be probed via search. Preserves input order.
pub fn filter_history_events<'a>(
    events: impl IntoIterator<Item = &'a ProcessHistoryEvent>,
    query: &str,
    filter: HistoryFilter,
    hide_sensitive: bool,
) -> Vec<&'a ProcessHistoryEvent> {
    let q = query.trim().to_ascii_lowercase();
    events
        .into_iter()
        .filter(|ev| {
            if !ev.flags.matches_filter(filter) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            if ev.name.to_ascii_lowercase().contains(&q)
                || ev
                    .previous_name
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().contains(&q))
                || ev.key.pid.to_string().contains(&q)
                || ev.ppid.to_string().contains(&q)
                || ev.summary_note.to_ascii_lowercase().contains(&q)
            {
                return true;
            }
            if let Field::Available(path) = &ev.last_record.image_path {
                let searchable = mask_sensitive(path, SensitiveKind::Path, hide_sensitive);
                if searchable.to_ascii_lowercase().contains(&q) {
                    return true;
                }
            }
            false
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Bounded session-only CPU & memory sparkline series (v0.2.0 Phase 4)
// ---------------------------------------------------------------------------

/// Maximum number of samples retained per process sparkline series.
pub const SPARKLINE_WINDOW: usize = 60;

/// Maximum number of live process sparkline series tracked simultaneously.
pub const MAX_LIVE_SERIES: usize = 1_024;

/// Maximum number of exited process sparkline series retained in memory.
pub const MAX_EXITED_SERIES: usize = 128;

/// Single polling-tick observation stored inside a [`ProcessMetricSeries`].
///
/// Unavailable metrics (or non-finite CPU values) are stored as `None` so
/// sparklines render explicit gaps rather than fabricating zeros.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricSample {
    pub observed_at_ms: TimestampMs,
    pub cpu_percent: Option<f32>,
    pub private_working_set_bytes: Option<u64>,
    pub working_set_bytes: Option<u64>,
}

impl MetricSample {
    fn from_record(record: &ProcessRecord, observed_at_ms: TimestampMs) -> Self {
        let cpu_percent = match record.cpu_percent {
            Field::Available(v) if v.is_finite() => Some(v),
            _ => None,
        };
        let private_working_set_bytes = match record.private_working_set_bytes {
            Field::Available(v) => Some(v),
            Field::Unavailable(_) => None,
        };
        let working_set_bytes = match record.working_set_bytes {
            Field::Available(v) => Some(v),
            Field::Unavailable(_) => None,
        };
        Self {
            observed_at_ms,
            cpu_percent,
            private_working_set_bytes,
            working_set_bytes,
        }
    }
}

/// Explicit memory measurement basis plotted by a memory sparkline.
///
/// A single series never mixes Private Working Set and Working Set values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemorySeriesBasis {
    PrivateWorkingSet,
    WorkingSet,
}

impl MemorySeriesBasis {
    /// Human-readable basis label shown directly in sparkline headers and tooltips.
    pub const fn label(self) -> &'static str {
        match self {
            MemorySeriesBasis::PrivateWorkingSet => "Private WS",
            MemorySeriesBasis::WorkingSet => "Working Set",
        }
    }
}

/// Fixed-window metric history for one distinct process lifetime.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessMetricSeries {
    pub key: ProcessKey,
    pub name: String,
    pub ppid: u32,
    pub exited_at_ms: Option<TimestampMs>,
    /// `true` when the latest sample reported `UnavailableReason::AwaitingNextSample` for CPU.
    pub cpu_awaiting_next_sample: bool,
    samples: VecDeque<MetricSample>,
    inserted_seq: u64,
    exited_seq: Option<u64>,
}

impl ProcessMetricSeries {
    fn new(record: &ProcessRecord, observed_at_ms: TimestampMs, inserted_seq: u64) -> Self {
        let mut series = Self {
            key: record.key,
            name: record.name.clone(),
            ppid: record.ppid,
            exited_at_ms: None,
            cpu_awaiting_next_sample: matches!(
                record.cpu_percent,
                Field::Unavailable(UnavailableReason::AwaitingNextSample)
            ),
            samples: VecDeque::with_capacity(8),
            inserted_seq,
            exited_seq: None,
        };
        series.push_record(record, observed_at_ms);
        series
    }

    fn push_record(&mut self, record: &ProcessRecord, observed_at_ms: TimestampMs) {
        self.cpu_awaiting_next_sample = matches!(
            record.cpu_percent,
            Field::Unavailable(UnavailableReason::AwaitingNextSample)
        );
        if self.samples.len() >= SPARKLINE_WINDOW {
            self.samples.pop_front();
        }
        self.samples
            .push_back(MetricSample::from_record(record, observed_at_ms));
    }

    /// Chronological buffered samples (oldest at front, newest at back).
    pub fn samples(&self) -> &VecDeque<MetricSample> {
        &self.samples
    }

    /// Number of samples currently buffered (capped at [`SPARKLINE_WINDOW`]).
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Returns `true` until at least two samples have been recorded.
    pub fn is_collecting(&self) -> bool {
        self.samples.len() < 2
    }

    /// Actual elapsed time in milliseconds between the oldest and newest buffered samples.
    ///
    /// Returns `0` when fewer than two samples are present.
    pub fn elapsed_ms(&self) -> i64 {
        match (self.samples.front(), self.samples.back()) {
            (Some(first), Some(last)) if self.samples.len() >= 2 => last
                .observed_at_ms
                .saturating_sub(first.observed_at_ms)
                .max(0),
            _ => 0,
        }
    }

    /// Most recently sampled CPU percent, if available.
    pub fn current_cpu(&self) -> Option<f32> {
        self.samples.back().and_then(|s| s.cpu_percent)
    }

    /// Peak finite CPU percent across all buffered samples.
    pub fn peak_cpu(&self) -> Option<f32> {
        self.samples
            .iter()
            .filter_map(|s| s.cpu_percent)
            .filter(|v| v.is_finite())
            .reduce(f32::max)
    }

    /// Count of buffered samples with a finite CPU observation.
    pub fn valid_cpu_count(&self) -> usize {
        self.samples
            .iter()
            .filter(|s| s.cpu_percent.is_some())
            .count()
    }

    /// Selects the single, consistent memory basis for this series.
    ///
    /// Uses [`MemorySeriesBasis::PrivateWorkingSet`] whenever any buffered sample has
    /// Private WS. Falls back to [`MemorySeriesBasis::WorkingSet`] only when zero
    /// buffered samples have Private WS and at least one sample has Working Set.
    /// Never mixes both bases inside the same series.
    pub fn memory_basis(&self) -> MemorySeriesBasis {
        let has_pws = self
            .samples
            .iter()
            .any(|s| s.private_working_set_bytes.is_some());
        if has_pws {
            return MemorySeriesBasis::PrivateWorkingSet;
        }
        let has_ws = self.samples.iter().any(|s| s.working_set_bytes.is_some());
        if has_ws {
            MemorySeriesBasis::WorkingSet
        } else {
            MemorySeriesBasis::PrivateWorkingSet
        }
    }

    /// Extracts the memory reading matching `basis` from `sample` (never falls back across bases).
    pub fn memory_value_for(sample: &MetricSample, basis: MemorySeriesBasis) -> Option<u64> {
        match basis {
            MemorySeriesBasis::PrivateWorkingSet => sample.private_working_set_bytes,
            MemorySeriesBasis::WorkingSet => sample.working_set_bytes,
        }
    }

    /// Most recently sampled memory bytes on `basis`, if available.
    pub fn current_memory(&self, basis: MemorySeriesBasis) -> Option<u64> {
        self.samples
            .back()
            .and_then(|s| Self::memory_value_for(s, basis))
    }

    /// Peak memory bytes on `basis` across all buffered samples.
    pub fn peak_memory(&self, basis: MemorySeriesBasis) -> Option<u64> {
        self.samples
            .iter()
            .filter_map(|s| Self::memory_value_for(s, basis))
            .max()
    }

    /// Count of buffered samples with a valid memory observation on `basis`.
    pub fn valid_memory_count(&self, basis: MemorySeriesBasis) -> usize {
        self.samples
            .iter()
            .filter(|s| Self::memory_value_for(s, basis).is_some())
            .count()
    }
}

/// Bounded, session-only store of per-process CPU & memory sparkline series.
///
/// ### Eviction & Lifetime Policy
///
/// 1. **Per-process window (`SPARKLINE_WINDOW = 60`):** Each series keeps a FIFO ring
///    of the 60 most recent ticks. Samples are appended on **every** snapshot tick even
///    when metrics are unchanged (bypassing `diff_rows` deadbands).
/// 2. **Distinct lifetimes:** Series are keyed by [`ProcessKey::id()`]. A verified PID
///    reuse receives a new key, freezing the old lifetime into `exited` and starting a
///    fresh `live` series. For unverified keys (`"{pid}:unknown"`), if `name` or `ppid`
///    changes, the previous series is archived into `exited` under a disambiguated key
///    so distinct processes are never spliced together.
/// 3. **Live cap (`MAX_LIVE_SERIES = 1_024`):**
///    - Absent or split live series are moved into `exited` first to free live slots.
///    - Already-tracked live series always receive the new sample (avoiding thrashing
///      when more than 1,024 processes run concurrently).
///    - New processes beyond the cap are admitted only when in `protected_ids` (such as
///      the active selection or graph focus), evicting the oldest non-protected live
///      series (`live_evicted_for_protected += 1`). Non-protected overflow newcomers are
///      skipped (`live_overflow_skipped += 1`) until live slots open.
/// 4. **Exited cap (`MAX_EXITED_SERIES = 128`):**
///    - Exited series retain their frozen history with `exited_at_ms = Some(observed_at_ms)`.
///    - When `exited.len() > MAX_EXITED_SERIES`, the oldest (`min exited_seq`, FIFO)
///      non-protected exited series is evicted (`exited_evicted_count += 1`). Protected
///      pinned selections are preserved unless every entry in `exited` is protected, in
///      which case the oldest overall is evicted to enforce the hard cap.
#[derive(Debug, Clone, Default)]
pub struct MetricSeriesStore {
    live: HashMap<String, ProcessMetricSeries>,
    exited: HashMap<String, ProcessMetricSeries>,
    next_seq: u64,
    live_overflow_skipped: u64,
    live_evicted_for_protected: u64,
    exited_evicted_count: u64,
}

impl MetricSeriesStore {
    /// Creates an empty session sparkline store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one snapshot tick across live processes, recording even unchanged values.
    ///
    /// `protected_ids` lists exact [`ProcessKey::id()`] strings (e.g., active Explorer
    /// selection and Process Graph focus) that should be retained against eviction.
    pub fn record_snapshot(
        &mut self,
        rows: &[ProcessRecord],
        observed_at_ms: TimestampMs,
        protected_ids: &[&str],
    ) {
        let protected: HashSet<&str> = protected_ids.iter().copied().collect();

        // First record wins when a snapshot contains duplicate key IDs.
        let mut live_row_by_id: HashMap<String, &ProcessRecord> =
            HashMap::with_capacity(rows.len());
        let mut ordered_ids: Vec<(String, &ProcessRecord)> = Vec::with_capacity(rows.len());
        for rec in rows {
            let id = rec.key.id();
            if let std::collections::hash_map::Entry::Vacant(entry) =
                live_row_by_id.entry(id.clone())
            {
                entry.insert(rec);
                ordered_ids.push((id, rec));
            }
        }

        // 1. Archive live series that disappeared or split on an unverified identity change.
        let mut to_archive: Vec<String> = Vec::new();
        for (id, existing) in &self.live {
            match live_row_by_id.get(id) {
                None => to_archive.push(id.clone()),
                Some(rec)
                    if !rec.key.is_verified()
                        && (existing.name != rec.name || existing.ppid != rec.ppid) =>
                {
                    to_archive.push(id.clone());
                }
                Some(_) => {}
            }
        }
        for id in to_archive {
            if let Some(mut series) = self.live.remove(&id) {
                self.next_seq = self.next_seq.saturating_add(1);
                series.exited_at_ms = Some(observed_at_ms);
                series.exited_seq = Some(self.next_seq);
                let archive_key = if self.exited.contains_key(&id) {
                    format!("{id}#{}", series.inserted_seq)
                } else {
                    id
                };
                self.exited.insert(archive_key, series);
            }
        }

        // 2. Append to every already-tracked live series (prevents thrashing > MAX_LIVE_SERIES).
        let mut newcomers: Vec<(String, &ProcessRecord)> = Vec::new();
        for (id, rec) in ordered_ids {
            if let Some(series) = self.live.get_mut(&id) {
                series.name.clone_from(&rec.name);
                series.ppid = rec.ppid;
                series.push_record(rec, observed_at_ms);
            } else {
                newcomers.push((id, rec));
            }
        }

        // 3. Admit newcomers within MAX_LIVE_SERIES (protecting active selections).
        for (id, rec) in newcomers {
            if self.live.len() < MAX_LIVE_SERIES {
                self.next_seq = self.next_seq.saturating_add(1);
                let seq = self.next_seq;
                self.live
                    .insert(id, ProcessMetricSeries::new(rec, observed_at_ms, seq));
            } else if protected.contains(id.as_str()) {
                let victim = self
                    .live
                    .iter()
                    .filter(|(k, _)| !protected.contains(k.as_str()))
                    .min_by_key(|(_, s)| s.inserted_seq)
                    .map(|(k, _)| k.clone());
                if let Some(victim_key) = victim {
                    self.live.remove(&victim_key);
                    self.live_evicted_for_protected =
                        self.live_evicted_for_protected.saturating_add(1);
                    self.next_seq = self.next_seq.saturating_add(1);
                    let seq = self.next_seq;
                    self.live
                        .insert(id, ProcessMetricSeries::new(rec, observed_at_ms, seq));
                } else {
                    self.live_overflow_skipped = self.live_overflow_skipped.saturating_add(1);
                }
            } else {
                self.live_overflow_skipped = self.live_overflow_skipped.saturating_add(1);
            }
        }

        // 4. Enforce MAX_EXITED_SERIES via FIFO eviction, protecting active selections.
        while self.exited.len() > MAX_EXITED_SERIES {
            let victim = self
                .exited
                .iter()
                .filter(|(k, s)| {
                    !protected.contains(k.as_str()) && !protected.contains(s.key.id().as_str())
                })
                .min_by_key(|(_, s)| s.exited_seq.unwrap_or(0))
                .map(|(k, _)| k.clone())
                .or_else(|| {
                    self.exited
                        .iter()
                        .min_by_key(|(_, s)| s.exited_seq.unwrap_or(0))
                        .map(|(k, _)| k.clone())
                });
            let Some(victim_key) = victim else {
                break;
            };
            self.exited.remove(&victim_key);
            self.exited_evicted_count = self.exited_evicted_count.saturating_add(1);
        }
    }

    /// Looks up a series by exact [`ProcessKey::id()`], checking live first then exited.
    pub fn get(&self, key_id: &str) -> Option<&ProcessMetricSeries> {
        self.live.get(key_id).or_else(|| self.exited.get(key_id))
    }

    /// Looks up a currently live series by exact [`ProcessKey::id()`].
    pub fn get_live(&self, key_id: &str) -> Option<&ProcessMetricSeries> {
        self.live.get(key_id)
    }

    /// Looks up an archived exited series by exact [`ProcessKey::id()`].
    pub fn get_exited(&self, key_id: &str) -> Option<&ProcessMetricSeries> {
        self.exited.get(key_id)
    }

    pub fn live_len(&self) -> usize {
        self.live.len()
    }

    pub fn exited_len(&self) -> usize {
        self.exited.len()
    }

    pub fn live_overflow_skipped(&self) -> u64 {
        self.live_overflow_skipped
    }

    pub fn live_evicted_for_protected(&self) -> u64 {
        self.live_evicted_for_protected
    }

    pub fn exited_evicted_count(&self) -> u64 {
        self.exited_evicted_count
    }

    /// Clears all buffered live and exited series and eviction counters.
    pub fn clear(&mut self) {
        self.live.clear();
        self.exited.clear();
        self.live_overflow_skipped = 0;
        self.live_evicted_for_protected = 0;
        self.exited_evicted_count = 0;
    }
}

/// Formats an elapsed sample span concisely using actual wall-clock milliseconds.
pub fn format_elapsed_duration(elapsed_ms: i64) -> String {
    if elapsed_ms <= 0 {
        "0 s".to_string()
    } else if elapsed_ms < 1_000 {
        "<1 s".to_string()
    } else if elapsed_ms < 60_000 {
        format!("{} s", elapsed_ms / 1_000)
    } else if elapsed_ms < 3_600_000 {
        let total_s = elapsed_ms / 1_000;
        let mins = total_s / 60;
        let secs = total_s % 60;
        format!("{mins}m {secs:02}s")
    } else {
        let total_m = elapsed_ms / 60_000;
        let hrs = total_m / 60;
        let mins = total_m % 60;
        format!("{hrs}h {mins:02}m")
    }
}
