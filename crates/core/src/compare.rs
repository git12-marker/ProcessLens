//! Pure, bounded in-memory snapshot storage and comparison built on [`diff_rows`].
//!
//! All memory deltas are signed (`i128`) and keep Private Working Set and
//! Working Set strictly separate. Simultaneous change categories (for example,
//! `topology_changed` **and** `metrics_changed` on the same process) are
//! preserved via [`ChangeFlags`].

use crate::availability::{Field, TimestampMs, UnavailableReason};
use crate::identity::{
    CPU_DELTA_DEADBAND, MEMORY_DELTA_DEADBAND_BYTES, ProcessKey, ProcessRecord, diff_rows,
};
use crate::settings::{SensitiveKind, mask_sensitive};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use thiserror::Error;

/// Maximum number of snapshots retained in memory at once.
pub const MAX_SNAPSHOTS: usize = 8;

/// Maximum length (in Unicode scalar values) of a user-assigned snapshot label.
pub const MAX_SNAPSHOT_LABEL_CHARS: usize = 48;

/// Maximum combined number of [`ProcessRecord`] entries across all retained
/// snapshots so large machines (e.g., 1,500+ processes) stay bounded.
pub const MAX_TOTAL_SNAPSHOT_RECORDS: usize = 4_000;

/// Monotonic identifier assigned to a captured [`ProcessSnapshot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SnapshotId(pub u64);

/// Origin of a captured snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SnapshotSource {
    LaunchBaseline,
    Live,
    Paused,
}

impl SnapshotSource {
    pub const fn label(self) -> &'static str {
        match self {
            SnapshotSource::LaunchBaseline => "Baseline",
            SnapshotSource::Live => "Live",
            SnapshotSource::Paused => "Paused",
        }
    }
}

/// Immutable frozen snapshot of observed processes at a single moment.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessSnapshot {
    pub id: SnapshotId,
    pub label: String,
    pub captured_at_ms: TimestampMs,
    pub source: SnapshotSource,
    pub records: Arc<Vec<ProcessRecord>>,
}

impl ProcessSnapshot {
    pub fn record_count(&self) -> usize {
        self.records.len()
    }
}

/// Error returned when a snapshot cannot be stored without violating bounds or
/// evicting a currently pinned baseline (`A`) or target (`B`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SnapshotStoreError {
    #[error(
        "snapshot has {count} processes, exceeding the total in-memory snapshot limit of {limit}"
    )]
    SnapshotExceedsLimit { count: usize, limit: usize },
    #[error(
        "cannot fit new snapshot ({needed} records) without evicting a pinned snapshot; delete or unpin one first"
    )]
    PinnedSnapshotsPreventEviction { needed: usize },
    #[error("snapshot name cannot be empty")]
    EmptyLabel,
}

/// Bounded in-memory store holding up to [`MAX_SNAPSHOTS`] snapshots and at
/// most [`MAX_TOTAL_SNAPSHOT_RECORDS`] total process records across them.
#[derive(Debug, Clone, Default)]
pub struct SnapshotStore {
    next_id: u64,
    snapshots: Vec<ProcessSnapshot>,
    total_records: usize,
}

impl SnapshotStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshots(&self) -> &[ProcessSnapshot] {
        &self.snapshots
    }

    pub fn len(&self) -> usize {
        self.snapshots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    pub fn total_records(&self) -> usize {
        self.total_records
    }

    pub fn get(&self, id: SnapshotId) -> Option<&ProcessSnapshot> {
        self.snapshots.iter().find(|s| s.id == id)
    }

    /// Captures `records` as an immutable snapshot, evicting oldest unpinned
    /// snapshots (neither `pinned_a` nor `pinned_b`) as needed to satisfy
    /// [`MAX_SNAPSHOTS`] and [`MAX_TOTAL_SNAPSHOT_RECORDS`].
    ///
    /// Returns the new [`SnapshotId`] and the IDs of any evicted snapshots.
    pub fn capture(
        &mut self,
        label: String,
        captured_at_ms: TimestampMs,
        source: SnapshotSource,
        records: Vec<ProcessRecord>,
        pinned_a: Option<SnapshotId>,
        pinned_b: Option<SnapshotId>,
    ) -> Result<(SnapshotId, Vec<SnapshotId>), SnapshotStoreError> {
        let new_len = records.len();
        if new_len > MAX_TOTAL_SNAPSHOT_RECORDS {
            return Err(SnapshotStoreError::SnapshotExceedsLimit {
                count: new_len,
                limit: MAX_TOTAL_SNAPSHOT_RECORDS,
            });
        }

        // Pre-plan evictions so an error never mutates existing snapshots.
        let mut would_evict: Vec<usize> = Vec::new();
        let mut sim_count = self.snapshots.len();
        let mut sim_records = self.total_records;

        while sim_count >= MAX_SNAPSHOTS || sim_records + new_len > MAX_TOTAL_SNAPSHOT_RECORDS {
            let candidate = self.snapshots.iter().enumerate().find(|(idx, s)| {
                !would_evict.contains(idx) && Some(s.id) != pinned_a && Some(s.id) != pinned_b
            });
            let Some((idx, snap)) = candidate else {
                return Err(SnapshotStoreError::PinnedSnapshotsPreventEviction { needed: new_len });
            };
            would_evict.push(idx);
            sim_count -= 1;
            sim_records = sim_records.saturating_sub(snap.records.len());
        }

        let mut evicted_ids = Vec::with_capacity(would_evict.len());
        if !would_evict.is_empty() {
            // Remove highest indices first to preserve ordering of remaining snapshots.
            would_evict.sort_unstable_by(|a, b| b.cmp(a));
            for idx in would_evict {
                let removed = self.snapshots.remove(idx);
                self.total_records = self.total_records.saturating_sub(removed.records.len());
                evicted_ids.push(removed.id);
            }
            evicted_ids.reverse();
        }

        self.next_id += 1;
        let id = SnapshotId(self.next_id);
        self.total_records += new_len;
        self.snapshots.push(ProcessSnapshot {
            id,
            label,
            captured_at_ms,
            source,
            records: Arc::new(records),
        });
        Ok((id, evicted_ids))
    }

    /// Renames an existing snapshot, trimming whitespace and clamping to
    /// [`MAX_SNAPSHOT_LABEL_CHARS`]. Rejects empty/whitespace-only labels.
    ///
    /// Returns `Ok(true)` if renamed, `Ok(false)` if `id` was not found.
    pub fn rename(
        &mut self,
        id: SnapshotId,
        new_label: String,
    ) -> Result<bool, SnapshotStoreError> {
        let trimmed = new_label.trim();
        if trimmed.is_empty() {
            return Err(SnapshotStoreError::EmptyLabel);
        }
        let clamped: String = trimmed.chars().take(MAX_SNAPSHOT_LABEL_CHARS).collect();
        if let Some(snap) = self.snapshots.iter_mut().find(|s| s.id == id) {
            snap.label = clamped;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Removes the snapshot with `id`, returning `true` if it existed.
    pub fn delete(&mut self, id: SnapshotId) -> bool {
        if let Some(pos) = self.snapshots.iter().position(|s| s.id == id) {
            let removed = self.snapshots.remove(pos);
            self.total_records = self.total_records.saturating_sub(removed.records.len());
            true
        } else {
            false
        }
    }

    /// Deletes all snapshots except `keep_a` and `keep_b`. Returns the count removed.
    pub fn clear_unpinned(
        &mut self,
        keep_a: Option<SnapshotId>,
        keep_b: Option<SnapshotId>,
    ) -> usize {
        let before = self.snapshots.len();
        self.snapshots
            .retain(|s| Some(s.id) == keep_a || Some(s.id) == keep_b);
        self.total_records = self.snapshots.iter().map(|s| s.records.len()).sum();
        before - self.snapshots.len()
    }
}

/// Which target is compared against baseline snapshot `A`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompareTarget {
    Snapshot(SnapshotId),
    Live,
}

/// Non-exclusive change flags preserving simultaneous change categories.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeFlags {
    pub added: bool,
    pub removed: bool,
    pub topology_changed: bool,
    pub metrics_changed: bool,
    pub pid_reused: bool,
}

impl ChangeFlags {
    pub fn any(self) -> bool {
        self.added
            || self.removed
            || self.topology_changed
            || self.metrics_changed
            || self.pid_reused
    }

    pub fn matches_filter(self, filter: CompareFilter) -> bool {
        match filter {
            CompareFilter::All => self.any(),
            CompareFilter::Added => self.added,
            CompareFilter::Removed => self.removed,
            CompareFilter::PidReused => self.pid_reused,
            CompareFilter::Topology => self.topology_changed,
            CompareFilter::Metrics => self.metrics_changed,
        }
    }
}

/// Filter chips for Snapshot Comparison rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CompareFilter {
    #[default]
    All,
    Added,
    Removed,
    PidReused,
    Topology,
    Metrics,
}

/// Sortable columns for the Snapshot Comparison table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CompareSortColumn {
    Name,
    Pid,
    CpuDelta,
    #[default]
    PrivateWsDelta,
    WorkingSetDelta,
}

/// Direction for sorting Snapshot Comparison rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CompareSortDirection {
    Asc,
    #[default]
    Desc,
}

/// Signed delta for one metric on a single explicit measurement basis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SignedDelta<V, D> {
    Paired { before: V, after: V, delta: D },
    BecameAvailable(V),
    BecameUnavailable(V),
    BothUnavailable(UnavailableReason),
}

impl<V, D> SignedDelta<V, D> {
    pub fn is_paired(&self) -> bool {
        matches!(self, SignedDelta::Paired { .. })
    }
}

/// Alias for signed byte deltas (`i128` avoids overflow/underflow on `u64` subtraction).
pub type ByteDelta = SignedDelta<u64, i128>;
/// Alias for signed CPU percentage deltas.
pub type CpuDelta = SignedDelta<f32, f32>;

/// Paired summary totals computed for one explicit memory measurement basis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryBasisSummary {
    pub paired_count: usize,
    pub net_delta_bytes: i128,
    pub excluded_unavailable_count: usize,
}

/// Aggregate counts and per-basis paired memory deltas for a comparison.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ComparisonSummary {
    pub total_changed_rows: usize,
    pub added_count: usize,
    pub removed_count: usize,
    pub pid_reused_count: usize,
    pub topology_changed_count: usize,
    pub metrics_changed_count: usize,
    pub unchanged_count: usize,
    /// Net delta summed strictly over rows where Private WS is available on both sides.
    pub private_ws: MemoryBasisSummary,
    /// Net delta summed strictly over rows where Working Set is available on both sides.
    pub working_set: MemoryBasisSummary,
}

/// One row in a [`SnapshotComparison`].
#[derive(Debug, Clone, PartialEq)]
pub struct ComparisonRow {
    pub row_id: String,
    pub key: ProcessKey,
    pub previous_key: Option<ProcessKey>,
    pub name: String,
    pub previous_name: Option<String>,
    pub flags: ChangeFlags,
    pub prev: Option<ProcessRecord>,
    pub next: Option<ProcessRecord>,
    pub cpu_delta: CpuDelta,
    /// Private Working Set delta (never falls back to Working Set).
    pub private_ws_delta: ByteDelta,
    /// Working Set delta (tracked separately from Private Working Set).
    pub working_set_delta: ByteDelta,
    pub thread_delta: Option<i64>,
    pub topology_note: Option<String>,
    pub image_path_display: Option<String>,
    pub identity_verified: bool,
}

/// Complete comparison result between baseline snapshot `A` and target `B`.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotComparison {
    pub baseline_label: String,
    pub baseline_at_ms: TimestampMs,
    pub target_label: String,
    pub target_at_ms: TimestampMs,
    pub rows: Vec<ComparisonRow>,
    pub summary: ComparisonSummary,
}

fn compute_cpu_delta(before: &Field<f32>, after: &Field<f32>) -> CpuDelta {
    match (before, after) {
        (Field::Available(a), Field::Available(b)) if !a.is_nan() && !b.is_nan() => {
            CpuDelta::Paired {
                before: *a,
                after: *b,
                delta: *b - *a,
            }
        }
        (Field::Unavailable(_), Field::Available(b)) if !b.is_nan() => {
            CpuDelta::BecameAvailable(*b)
        }
        (Field::Available(a), Field::Unavailable(_)) if !a.is_nan() => {
            CpuDelta::BecameUnavailable(*a)
        }
        (Field::Unavailable(_), Field::Unavailable(r)) => CpuDelta::BothUnavailable(*r),
        (Field::Unavailable(r), _) | (_, Field::Unavailable(r)) => CpuDelta::BothUnavailable(*r),
        _ => CpuDelta::BothUnavailable(UnavailableReason::AwaitingNextSample),
    }
}

fn compute_byte_delta(before: &Field<u64>, after: &Field<u64>) -> ByteDelta {
    match (before, after) {
        (Field::Available(a), Field::Available(b)) => ByteDelta::Paired {
            before: *a,
            after: *b,
            delta: i128::from(*b) - i128::from(*a),
        },
        (Field::Unavailable(_), Field::Available(b)) => ByteDelta::BecameAvailable(*b),
        (Field::Available(a), Field::Unavailable(_)) => ByteDelta::BecameUnavailable(*a),
        (Field::Unavailable(_), Field::Unavailable(r)) => ByteDelta::BothUnavailable(*r),
    }
}

fn cpu_differs(before: &Field<f32>, after: &Field<f32>) -> bool {
    match (before, after) {
        (Field::Available(a), Field::Available(b)) => {
            if a.is_nan() || b.is_nan() {
                a.is_nan() != b.is_nan()
            } else {
                (a - b).abs() >= CPU_DELTA_DEADBAND
            }
        }
        (Field::Unavailable(a), Field::Unavailable(b)) => a != b,
        _ => true,
    }
}

fn bytes_differ(before: &Field<u64>, after: &Field<u64>) -> bool {
    match (before, after) {
        (Field::Available(a), Field::Available(b)) => a.abs_diff(*b) >= MEMORY_DELTA_DEADBAND_BYTES,
        (Field::Unavailable(a), Field::Unavailable(b)) => a != b,
        _ => true,
    }
}

fn record_metrics_differ(prev: &ProcessRecord, next: &ProcessRecord) -> bool {
    cpu_differs(&prev.cpu_percent, &next.cpu_percent)
        || bytes_differ(
            &prev.private_working_set_bytes,
            &next.private_working_set_bytes,
        )
        || bytes_differ(&prev.working_set_bytes, &next.working_set_bytes)
        || prev.thread_count != next.thread_count
}

fn describe_topology_change(prev: &ProcessRecord, next: &ProcessRecord) -> String {
    let mut parts = Vec::new();
    if prev.name != next.name {
        parts.push("name".to_string());
    }
    if prev.ppid != next.ppid {
        parts.push(format!("PPID {}→{}", prev.ppid, next.ppid));
    }
    if prev.access != next.access {
        parts.push("access".to_string());
    }
    if prev.identity_verified != next.identity_verified {
        parts.push("identity".to_string());
    }
    if prev.image_path != next.image_path {
        parts.push("path".to_string());
    }
    if parts.is_empty() {
        "topology changed".to_string()
    } else {
        parts.join(", ")
    }
}

fn display_image_path(record: &ProcessRecord, hide_sensitive: bool) -> Option<String> {
    match &record.image_path {
        Field::Available(path) if !path.is_empty() => {
            Some(mask_sensitive(path, SensitiveKind::Path, hide_sensitive))
        }
        _ => None,
    }
}

fn record_basis_summary(summary: &mut MemoryBasisSummary, delta: &ByteDelta) {
    match delta {
        ByteDelta::Paired { delta: d, .. } => {
            summary.paired_count += 1;
            summary.net_delta_bytes += *d;
        }
        _ => {
            summary.excluded_unavailable_count += 1;
        }
    }
}

/// Compares baseline snapshot `baseline` against `target_records` by reusing
/// [`diff_rows`], preserving simultaneous change categories, detecting PID reuse,
/// and keeping Private Working Set and Working Set deltas strictly separate.
pub fn compare_snapshots(
    baseline: &ProcessSnapshot,
    target_label: String,
    target_at_ms: TimestampMs,
    target_records: &[ProcessRecord],
    hide_sensitive: bool,
) -> SnapshotComparison {
    let diff = diff_rows(&baseline.records, target_records);
    let prev_by_id: HashMap<String, &ProcessRecord> =
        baseline.records.iter().map(|r| (r.key.id(), r)).collect();
    let next_by_id: HashMap<String, &ProcessRecord> =
        target_records.iter().map(|r| (r.key.id(), r)).collect();

    // Index removed records by PID so matching added records with the same PID
    // (different key.id()) are surfaced as explicit PID-reuse pairs while
    // retaining `added` + `removed` flags.
    let mut removed_by_pid: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for rem in &diff.removed {
        removed_by_pid
            .entry(rem.key.pid)
            .or_default()
            .push(rem.id.clone());
    }
    let mut paired_removed_ids: HashMap<String, ()> = HashMap::new();

    let mut rows = Vec::with_capacity(
        diff.added.len()
            + diff.removed.len()
            + diff.topology_changed.len()
            + diff.metrics_updated.len(),
    );
    let mut summary = ComparisonSummary::default();

    // 1. Added (and PID-reused pairs sharing a PID with a removed row).
    for rec in &diff.added {
        let id = rec.key.id();
        let reused_from = removed_by_pid
            .get_mut(&rec.key.pid)
            .and_then(|list| {
                let pos = list.iter().position(|rid| rid != &id)?;
                Some(list.remove(pos))
            })
            .and_then(|rid| {
                paired_removed_ids.insert(rid.clone(), ());
                prev_by_id.get(&rid).copied()
            });

        if let Some(old_rec) = reused_from {
            // Distinct process lifetimes on the same PID must NEVER be subtracted
            // as if they were the same process; report the new instance relative to
            // ProcessExited while retaining both `prev` and `next` for inspection.
            let cpu_delta = compute_cpu_delta(
                &Field::Unavailable(UnavailableReason::ProcessExited),
                &rec.cpu_percent,
            );
            let private_ws_delta = compute_byte_delta(
                &Field::Unavailable(UnavailableReason::ProcessExited),
                &rec.private_working_set_bytes,
            );
            let working_set_delta = compute_byte_delta(
                &Field::Unavailable(UnavailableReason::ProcessExited),
                &rec.working_set_bytes,
            );
            let flags = ChangeFlags {
                added: true,
                removed: true,
                topology_changed: true,
                metrics_changed: false,
                pid_reused: true,
            };
            // Do NOT include distinct PID-reuse instances in paired net Δ sums;
            // they are different process lifetimes.
            summary.added_count += 1;
            summary.removed_count += 1;
            summary.pid_reused_count += 1;
            summary.topology_changed_count += 1;
            summary.private_ws.excluded_unavailable_count += 1;
            summary.working_set.excluded_unavailable_count += 1;

            rows.push(ComparisonRow {
                row_id: format!("reuse:{}->{}", old_rec.key.id(), id),
                key: rec.key,
                previous_key: Some(old_rec.key),
                name: rec.name.clone(),
                previous_name: Some(old_rec.name.clone()),
                flags,
                prev: Some(old_rec.clone()),
                next: Some(rec.clone()),
                cpu_delta,
                private_ws_delta,
                working_set_delta,
                thread_delta: None,
                topology_note: Some(format!("PID reused ({} → {})", old_rec.name, rec.name)),
                image_path_display: display_image_path(rec, hide_sensitive),
                identity_verified: old_rec.key.is_verified() && rec.key.is_verified(),
            });
        } else {
            let cpu_delta = compute_cpu_delta(
                &Field::Unavailable(UnavailableReason::ProcessExited),
                &rec.cpu_percent,
            );
            let private_ws_delta = compute_byte_delta(
                &Field::Unavailable(UnavailableReason::ProcessExited),
                &rec.private_working_set_bytes,
            );
            let working_set_delta = compute_byte_delta(
                &Field::Unavailable(UnavailableReason::ProcessExited),
                &rec.working_set_bytes,
            );
            summary.added_count += 1;
            summary.private_ws.excluded_unavailable_count += 1;
            summary.working_set.excluded_unavailable_count += 1;

            rows.push(ComparisonRow {
                row_id: format!("add:{id}"),
                key: rec.key,
                previous_key: None,
                name: rec.name.clone(),
                previous_name: None,
                flags: ChangeFlags {
                    added: true,
                    ..ChangeFlags::default()
                },
                prev: None,
                next: Some(rec.clone()),
                cpu_delta,
                private_ws_delta,
                working_set_delta,
                thread_delta: None,
                topology_note: None,
                image_path_display: display_image_path(rec, hide_sensitive),
                identity_verified: rec.key.is_verified(),
            });
        }
    }

    // 2. Remaining unpaired removed rows.
    for rem in &diff.removed {
        if paired_removed_ids.contains_key(&rem.id) {
            continue;
        }
        let Some(old_rec) = prev_by_id.get(&rem.id).copied() else {
            continue;
        };
        let cpu_delta = compute_cpu_delta(
            &old_rec.cpu_percent,
            &Field::Unavailable(UnavailableReason::ProcessExited),
        );
        let private_ws_delta = compute_byte_delta(
            &old_rec.private_working_set_bytes,
            &Field::Unavailable(UnavailableReason::ProcessExited),
        );
        let working_set_delta = compute_byte_delta(
            &old_rec.working_set_bytes,
            &Field::Unavailable(UnavailableReason::ProcessExited),
        );
        summary.removed_count += 1;
        summary.private_ws.excluded_unavailable_count += 1;
        summary.working_set.excluded_unavailable_count += 1;

        rows.push(ComparisonRow {
            row_id: format!("rem:{}", rem.id),
            key: old_rec.key,
            previous_key: Some(old_rec.key),
            name: old_rec.name.clone(),
            previous_name: Some(old_rec.name.clone()),
            flags: ChangeFlags {
                removed: true,
                ..ChangeFlags::default()
            },
            prev: Some(old_rec.clone()),
            next: None,
            cpu_delta,
            private_ws_delta,
            working_set_delta,
            thread_delta: None,
            topology_note: None,
            image_path_display: display_image_path(old_rec, hide_sensitive),
            identity_verified: old_rec.key.is_verified(),
        });
    }

    // 3. Topology-changed rows — explicitly check metrics too so simultaneous
    //    `topology_changed` AND `metrics_changed` flags are both preserved.
    for rec in &diff.topology_changed {
        let id = rec.key.id();
        let Some(old_rec) = prev_by_id.get(&id).copied() else {
            continue;
        };
        let metrics_also_changed = record_metrics_differ(old_rec, rec);
        let cpu_delta = compute_cpu_delta(&old_rec.cpu_percent, &rec.cpu_percent);
        let private_ws_delta = compute_byte_delta(
            &old_rec.private_working_set_bytes,
            &rec.private_working_set_bytes,
        );
        let working_set_delta =
            compute_byte_delta(&old_rec.working_set_bytes, &rec.working_set_bytes);
        record_basis_summary(&mut summary.private_ws, &private_ws_delta);
        record_basis_summary(&mut summary.working_set, &working_set_delta);

        summary.topology_changed_count += 1;
        if metrics_also_changed {
            summary.metrics_changed_count += 1;
        }

        rows.push(ComparisonRow {
            row_id: format!("topo:{id}"),
            key: rec.key,
            previous_key: Some(old_rec.key),
            name: rec.name.clone(),
            previous_name: (old_rec.name != rec.name).then(|| old_rec.name.clone()),
            flags: ChangeFlags {
                topology_changed: true,
                metrics_changed: metrics_also_changed,
                ..ChangeFlags::default()
            },
            prev: Some(old_rec.clone()),
            next: Some(rec.clone()),
            cpu_delta,
            private_ws_delta,
            working_set_delta,
            thread_delta: Some(i64::from(rec.thread_count) - i64::from(old_rec.thread_count)),
            topology_note: Some(describe_topology_change(old_rec, rec)),
            image_path_display: display_image_path(rec, hide_sensitive),
            identity_verified: old_rec.key.is_verified() && rec.key.is_verified(),
        });
    }

    // 4. Metrics-only updated rows.
    for delta in &diff.metrics_updated {
        let (Some(old_rec), Some(new_rec)) = (
            prev_by_id.get(&delta.id).copied(),
            next_by_id.get(&delta.id).copied(),
        ) else {
            continue;
        };
        let cpu_delta = compute_cpu_delta(&old_rec.cpu_percent, &new_rec.cpu_percent);
        let private_ws_delta = compute_byte_delta(
            &old_rec.private_working_set_bytes,
            &new_rec.private_working_set_bytes,
        );
        let working_set_delta =
            compute_byte_delta(&old_rec.working_set_bytes, &new_rec.working_set_bytes);
        record_basis_summary(&mut summary.private_ws, &private_ws_delta);
        record_basis_summary(&mut summary.working_set, &working_set_delta);
        summary.metrics_changed_count += 1;

        rows.push(ComparisonRow {
            row_id: format!("met:{}", delta.id),
            key: new_rec.key,
            previous_key: Some(old_rec.key),
            name: new_rec.name.clone(),
            previous_name: None,
            flags: ChangeFlags {
                metrics_changed: true,
                ..ChangeFlags::default()
            },
            prev: Some(old_rec.clone()),
            next: Some(new_rec.clone()),
            cpu_delta,
            private_ws_delta,
            working_set_delta,
            thread_delta: Some(i64::from(new_rec.thread_count) - i64::from(old_rec.thread_count)),
            topology_note: None,
            image_path_display: display_image_path(new_rec, hide_sensitive),
            identity_verified: old_rec.key.is_verified() && new_rec.key.is_verified(),
        });
    }

    // Count unchanged pairs and include their paired deltas in net memory summaries.
    let mut changed_keys: HashMap<String, ()> = HashMap::with_capacity(
        diff.added.len() + diff.topology_changed.len() + diff.metrics_updated.len(),
    );
    for r in &diff.added {
        changed_keys.insert(r.key.id(), ());
    }
    for r in &diff.topology_changed {
        changed_keys.insert(r.key.id(), ());
    }
    for m in &diff.metrics_updated {
        changed_keys.insert(m.id.clone(), ());
    }
    for (id, new_rec) in &next_by_id {
        if changed_keys.contains_key(id) {
            continue;
        }
        if let Some(old_rec) = prev_by_id.get(id).copied() {
            summary.unchanged_count += 1;
            let pws_d = compute_byte_delta(
                &old_rec.private_working_set_bytes,
                &new_rec.private_working_set_bytes,
            );
            let ws_d = compute_byte_delta(&old_rec.working_set_bytes, &new_rec.working_set_bytes);
            record_basis_summary(&mut summary.private_ws, &pws_d);
            record_basis_summary(&mut summary.working_set, &ws_d);
        }
    }

    summary.total_changed_rows = rows.len();

    SnapshotComparison {
        baseline_label: baseline.label.clone(),
        baseline_at_ms: baseline.captured_at_ms,
        target_label,
        target_at_ms,
        rows,
        summary,
    }
}

/// Filters and sorts comparison rows for UI presentation.
pub fn filter_and_sort_comparison_rows<'a>(
    comparison: &'a SnapshotComparison,
    search_query: &str,
    filter: CompareFilter,
    sort_col: CompareSortColumn,
    sort_dir: CompareSortDirection,
) -> Vec<&'a ComparisonRow> {
    let q = search_query.trim().to_lowercase();
    let mut out: Vec<&'a ComparisonRow> = comparison
        .rows
        .iter()
        .filter(|row| {
            if !row.flags.matches_filter(filter) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            row.name.to_lowercase().contains(&q)
                || row
                    .previous_name
                    .as_deref()
                    .is_some_and(|n| n.to_lowercase().contains(&q))
                || row.key.pid.to_string().contains(&q)
                || row
                    .image_path_display
                    .as_deref()
                    .is_some_and(|p| p.to_lowercase().contains(&q))
                || row
                    .topology_note
                    .as_deref()
                    .is_some_and(|n| n.to_lowercase().contains(&q))
        })
        .collect();

    out.sort_by(|a, b| {
        let primary = match sort_col {
            CompareSortColumn::Name => a
                .name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase()),
            CompareSortColumn::Pid => a.key.pid.cmp(&b.key.pid),
            CompareSortColumn::CpuDelta => {
                let av = cpu_delta_sort_key(&a.cpu_delta);
                let bv = cpu_delta_sort_key(&b.cpu_delta);
                av.total_cmp(&bv)
            }
            CompareSortColumn::PrivateWsDelta => byte_delta_sort_key(&a.private_ws_delta)
                .cmp(&byte_delta_sort_key(&b.private_ws_delta)),
            CompareSortColumn::WorkingSetDelta => byte_delta_sort_key(&a.working_set_delta)
                .cmp(&byte_delta_sort_key(&b.working_set_delta)),
        };
        let directed = match sort_dir {
            CompareSortDirection::Asc => primary,
            CompareSortDirection::Desc => primary.reverse(),
        };
        directed
            .then_with(|| a.key.pid.cmp(&b.key.pid))
            .then_with(|| a.row_id.cmp(&b.row_id))
    });
    out
}

fn cpu_delta_sort_key(d: &CpuDelta) -> f32 {
    match d {
        CpuDelta::Paired { delta, .. } => *delta,
        CpuDelta::BecameAvailable(v) => *v,
        CpuDelta::BecameUnavailable(v) => -*v,
        CpuDelta::BothUnavailable(_) => f32::NEG_INFINITY,
    }
}

fn byte_delta_sort_key(d: &ByteDelta) -> i128 {
    match d {
        ByteDelta::Paired { delta, .. } => *delta,
        ByteDelta::BecameAvailable(v) => i128::from(*v),
        ByteDelta::BecameUnavailable(v) => -i128::from(*v),
        ByteDelta::BothUnavailable(_) => i128::MIN,
    }
}

/// Formats a signed byte delta with an explicit `+` / `-` sign (e.g., `+48.2 MB`, `-14.1 MB`, `0 B`).
pub fn format_signed_bytes(delta_bytes: i128) -> String {
    if delta_bytes == 0 {
        return "0 B".to_string();
    }
    let sign = if delta_bytes > 0 { "+" } else { "-" };
    let mag = delta_bytes.unsigned_abs();
    const KB: u128 = 1_024;
    const MB: u128 = KB * 1_024;
    const GB: u128 = MB * 1_024;
    const TB: u128 = GB * 1_024;
    if mag >= TB {
        format!("{sign}{:.2} TB", mag as f64 / TB as f64)
    } else if mag >= GB {
        format!("{sign}{:.2} GB", mag as f64 / GB as f64)
    } else if mag >= MB {
        let v = mag as f64 / MB as f64;
        if v >= 100.0 {
            format!("{sign}{v:.0} MB")
        } else {
            format!("{sign}{v:.1} MB")
        }
    } else if mag >= KB {
        format!("{sign}{:.0} KB", mag as f64 / KB as f64)
    } else {
        format!("{sign}{mag} B")
    }
}

/// Formats a signed CPU delta with an explicit `+` / `-` sign (e.g., `+4.7%`, `-1.2%`, `0.0%`).
pub fn format_signed_cpu(delta_pct: f32) -> String {
    if !delta_pct.is_finite() {
        return "—".to_string();
    }
    if delta_pct.abs() < 0.05 {
        return "0.0%".to_string();
    }
    let sign = if delta_pct > 0.0 { "+" } else { "-" };
    format!("{sign}{:.1}%", delta_pct.abs())
}
