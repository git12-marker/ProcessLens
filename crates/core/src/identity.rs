//! Process identity, snapshot records, topology/metric diffs, and CPU deltas.

use crate::availability::{Field, TimestampMs, UnavailableReason};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// Deadband threshold for CPU percentage updates.
pub const CPU_DELTA_DEADBAND: f32 = 0.05;

/// Deadband threshold for working-set byte updates.
pub const MEMORY_DELTA_DEADBAND_BYTES: u64 = 4_096;

/// Stable identity of one process instance: PID + creation timestamp.
///
/// When `creation_time_ms` is `None`, identity falls back to PID alone and
/// PID-reuse protection cannot be guaranteed for that entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessKey {
    pub pid: u32,
    #[serde(default)]
    pub creation_time_ms: Option<TimestampMs>,
}

impl ProcessKey {
    /// Stable string identifier used across IPC, UI maps, and graph edges.
    pub fn id(&self) -> String {
        match self.creation_time_ms {
            Some(ts) => format!("{}:{}", self.pid, ts),
            None => format!("{}:unknown", self.pid),
        }
    }

    /// Returns `true` when creation time was observed so PID reuse can be detected.
    pub fn is_verified(&self) -> bool {
        self.creation_time_ms.is_some()
    }
}

/// Access outcome when opening a process during snapshot enumeration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccessStatus {
    Accessible,
    AccessDenied,
    ExitedDuringEnumeration,
}

/// Compact snapshot row for one observed process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRecord {
    pub key: ProcessKey,
    pub ppid: u32,
    pub name: String,
    pub image_path: Field<String>,
    pub private_working_set_bytes: Field<u64>,
    pub working_set_bytes: Field<u64>,
    pub cpu_percent: Field<f32>,
    pub access: AccessStatus,
    #[serde(default)]
    pub identity_verified: bool,
    pub thread_count: u32,
}

impl ProcessRecord {
    /// Convenience accessor for the numeric PID.
    pub fn pid(&self) -> u32 {
        self.key.pid
    }
}

/// Summary of a process row that disappeared or was replaced by PID reuse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedRow {
    pub id: String,
    pub key: ProcessKey,
    pub name: String,
}

/// Metric-only update for an existing process whose topology did not change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricDelta {
    pub id: String,
    pub cpu_percent: Field<f32>,
    pub private_working_set_bytes: Field<u64>,
    pub working_set_bytes: Field<u64>,
    pub thread_count: u32,
}

/// Incremental diff between two consecutive snapshots, split into topology and
/// metric updates so charts and tables avoid unnecessary churn.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotDiff {
    pub added: Vec<ProcessRecord>,
    pub removed: Vec<RemovedRow>,
    pub topology_changed: Vec<ProcessRecord>,
    pub metrics_updated: Vec<MetricDelta>,
}

impl SnapshotDiff {
    /// Returns `true` when there are no additions, removals, topology changes,
    /// or metric updates above deadband.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.topology_changed.is_empty()
            && self.metrics_updated.is_empty()
    }
}

fn cpu_changed(prev: &Field<f32>, next: &Field<f32>) -> bool {
    match (prev, next) {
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

fn bytes_changed(prev: &Field<u64>, next: &Field<u64>) -> bool {
    match (prev, next) {
        (Field::Available(a), Field::Available(b)) => a.abs_diff(*b) >= MEMORY_DELTA_DEADBAND_BYTES,
        (Field::Unavailable(a), Field::Unavailable(b)) => a != b,
        _ => true,
    }
}

fn topology_differs(prev: &ProcessRecord, next: &ProcessRecord) -> bool {
    prev.ppid != next.ppid
        || prev.name != next.name
        || prev.access != next.access
        || prev.identity_verified != next.identity_verified
        || prev.image_path != next.image_path
}

fn metrics_differ(prev: &ProcessRecord, next: &ProcessRecord) -> bool {
    cpu_changed(&prev.cpu_percent, &next.cpu_percent)
        || bytes_changed(&prev.private_working_set_bytes, &next.private_working_set_bytes)
        || bytes_changed(&prev.working_set_bytes, &next.working_set_bytes)
        || prev.thread_count != next.thread_count
}

/// Computes the diff between `prev` and `next` snapshots indexed by `key.id()`.
///
/// - Unverified keys (`creation_time_ms.is_none()`) whose `name` or `ppid`
///   changed are emitted as `removed` + `added` rather than merged.
/// - `topology_changed` is emitted only when `ppid`, `name`, `access`,
///   `identity_verified`, or `image_path` changed.
/// - `metrics_updated` is emitted when CPU delta >= 0.05 (or availability
///   changed), memory delta >= 4096 bytes (or availability changed), or
///   `thread_count` changed.
pub fn diff_rows(prev: &[ProcessRecord], next: &[ProcessRecord]) -> SnapshotDiff {
    let prev_map: HashMap<String, &ProcessRecord> =
        prev.iter().map(|r| (r.key.id(), r)).collect();
    let mut next_ids: HashMap<String, ()> = HashMap::with_capacity(next.len());
    let mut diff = SnapshotDiff::default();

    for record in next {
        let id = record.key.id();
        next_ids.insert(id.clone(), ());

        match prev_map.get(&id) {
            None => diff.added.push(record.clone()),
            Some(old) => {
                if !record.key.is_verified()
                    && (old.name != record.name || old.ppid != record.ppid)
                {
                    diff.removed.push(RemovedRow {
                        id,
                        key: old.key,
                        name: old.name.clone(),
                    });
                    diff.added.push(record.clone());
                } else if topology_differs(old, record) {
                    diff.topology_changed.push(record.clone());
                } else if metrics_differ(old, record) {
                    diff.metrics_updated.push(MetricDelta {
                        id,
                        cpu_percent: record.cpu_percent.clone(),
                        private_working_set_bytes: record.private_working_set_bytes.clone(),
                        working_set_bytes: record.working_set_bytes.clone(),
                        thread_count: record.thread_count,
                    });
                }
            }
        }
    }

    for old in prev {
        let id = old.key.id();
        if !next_ids.contains_key(&id) {
            diff.removed.push(RemovedRow {
                id,
                key: old.key,
                name: old.name.clone(),
            });
        }
    }

    diff.added
        .sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.name.cmp(&b.name)));
    diff.removed
        .sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.name.cmp(&b.name)));
    diff.topology_changed.sort_by_key(|r| r.key);
    diff.metrics_updated.sort_by(|a, b| a.id.cmp(&b.id));
    diff
}

/// Computes CPU utilization percentage relative to total logical CPU capacity
/// from cumulative 100 ns CPU time deltas.
///
/// Returns `None` when `delta_wall_ms <= 0` or `logical_cpus == 0`.
pub fn cpu_percent(delta_cpu_100ns: u64, delta_wall_ms: i64, logical_cpus: u32) -> Option<f32> {
    if delta_wall_ms <= 0 || logical_cpus == 0 {
        return None;
    }
    let denom = delta_wall_ms as f64 * 10_000.0 * logical_cpus as f64;
    let pct = (100.0 * delta_cpu_100ns as f64 / denom).clamp(0.0, 100.0);
    Some(pct as f32)
}

/// Per-process CPU delta tracker keyed exclusively by verified [`ProcessKey`]s
/// (`creation_time_ms.is_some()`).
#[derive(Debug, Default)]
pub struct CpuTracker {
    last: HashMap<ProcessKey, (u64, TimestampMs)>,
}

impl CpuTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one CPU time observation (100 ns units) for `key`.
    ///
    /// - Returns `Unavailable(AccessDenied)` for unverified keys without
    ///   recording them, preventing cross-PID-reuse delta corruption.
    /// - Returns `Unavailable(AwaitingNextSample)` on the first observation of
    ///   a verified key (or when the wall-clock interval is non-positive).
    pub fn update(
        &mut self,
        key: ProcessKey,
        cpu_time_100ns: u64,
        wall_ms: TimestampMs,
        logical_cpus: u32,
    ) -> Field<f32> {
        if !key.is_verified() {
            return Field::Unavailable(UnavailableReason::AccessDenied);
        }

        let result = match self.last.get(&key) {
            None => {
                self.last.insert(key, (cpu_time_100ns, wall_ms));
                Field::Unavailable(UnavailableReason::AwaitingNextSample)
            }
            Some(&(prev_cpu, prev_wall)) => {
                let delta_wall = wall_ms - prev_wall;
                if delta_wall < 0 {
                    // Clock stepped backward; reset baseline.
                    self.last.insert(key, (cpu_time_100ns, wall_ms));
                    Field::Unavailable(UnavailableReason::AwaitingNextSample)
                } else if delta_wall == 0 {
                    // Preserve previous baseline so the next sample can compute a delta.
                    Field::Unavailable(UnavailableReason::AwaitingNextSample)
                } else {
                    let delta_cpu = cpu_time_100ns.saturating_sub(prev_cpu);
                    self.last.insert(key, (cpu_time_100ns, wall_ms));
                    match cpu_percent(delta_cpu, delta_wall, logical_cpus) {
                        Some(pct) => Field::Available(pct),
                        None => Field::Unavailable(UnavailableReason::AwaitingNextSample),
                    }
                }
            }
        };

        result
    }

    /// Drops tracked state for processes no longer present in the live snapshot.
    pub fn retain_keys(&mut self, keys: &BTreeSet<ProcessKey>) {
        self.last.retain(|k, _| keys.contains(k));
    }

    /// Number of verified process instances currently tracked.
    pub fn len(&self) -> usize {
        self.last.len()
    }

    /// Returns `true` when no verified process instances are tracked.
    pub fn is_empty(&self) -> bool {
        self.last.is_empty()
    }
}
