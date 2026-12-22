//! O(N) snapshot indexing and parent-child link classification with evidence.

use crate::availability::{
    Evidence, InferenceReason, RelationState, TIMESTAMP_TOLERANCE_MS, TimestampMs,
};
use crate::detail::ParentLinkSummary;
use crate::identity::ProcessRecord;
use std::collections::HashMap;

pub const PARENT_EVIDENCE_SOURCE: &str =
    "CreateToolhelp32Snapshot (TH32CS_SNAPPROCESS) + GetProcessTimes";

pub const PARENT_EVIDENCE_LIMIT: &str = "Windows allows a process creator to specify a different parent PID, so this shows the reported parent, not proof of the creator.";

/// Builds an O(N) lookup from PID to record slice index.
pub fn build_pid_index(records: &[ProcessRecord]) -> HashMap<u32, usize> {
    let mut index = HashMap::with_capacity(records.len());
    for (idx, record) in records.iter().enumerate() {
        index.entry(record.pid()).or_insert(idx);
    }
    index
}

/// Builds an O(N) lookup from reported parent PID to child record indices.
pub fn build_children_index(records: &[ProcessRecord]) -> HashMap<u32, Vec<usize>> {
    let mut children: HashMap<u32, Vec<usize>> = HashMap::new();
    for (idx, record) in records.iter().enumerate() {
        if record.ppid != 0 {
            children.entry(record.ppid).or_default().push(idx);
        }
    }
    children
}

/// Classifies the reported parent link of `child` using a single snapshot.
///
/// - `ppid == 0` or `ppid == child.pid()` returns `None`.
/// - Missing parent PID returns `Inferred(ParentExited)`.
/// - Either creation time missing returns `Inferred(TimestampsUnavailable)`.
/// - `parent_ts - child_ts > TIMESTAMP_TOLERANCE_MS` returns
///   `Inferred(PidReused)` with `parent_key: None` and `parent_name: None` so
///   the newer process is never linked as the parent.
/// - `|child_ts - parent_ts| <= TIMESTAMP_TOLERANCE_MS` returns
///   `Inferred(TimestampsTooClose)`.
/// - `child_ts - parent_ts > TIMESTAMP_TOLERANCE_MS` returns
///   `ReportedByWindows`.
pub fn classify_parent_link(
    child: &ProcessRecord,
    by_pid: &HashMap<u32, usize>,
    records: &[ProcessRecord],
    observed_at_ms: TimestampMs,
) -> Option<ParentLinkSummary> {
    let parent_pid = child.ppid;
    if parent_pid == 0 || parent_pid == child.pid() {
        return None;
    }

    let Some(&parent_idx) = by_pid.get(&parent_pid) else {
        return Some(ParentLinkSummary {
            reported_ppid: parent_pid,
            parent_key: None,
            parent_name: None,
            state: RelationState::Inferred,
            inference: Some(InferenceReason::ParentExited),
            evidence: Evidence {
                source: PARENT_EVIDENCE_SOURCE.into(),
                observed_at_ms,
                note: format!(
                    "Windows reports PID {parent_pid} as the parent of {} (PID {}), but no process with that PID is in the current snapshot. It exited before this observation.",
                    child.name,
                    child.pid()
                ),
                limit: PARENT_EVIDENCE_LIMIT.into(),
                technical_detail: Some(format!("reported_ppid={parent_pid}; status=missing")),
            },
        });
    };

    let parent = &records[parent_idx];
    match (child.key.creation_time_ms, parent.key.creation_time_ms) {
        (Some(child_ts), Some(parent_ts)) => {
            let delta = child_ts - parent_ts;
            if parent_ts - child_ts > TIMESTAMP_TOLERANCE_MS {
                Some(ParentLinkSummary {
                    reported_ppid: parent_pid,
                    parent_key: None,
                    parent_name: None,
                    state: RelationState::Inferred,
                    inference: Some(InferenceReason::PidReused),
                    evidence: Evidence {
                        source: PARENT_EVIDENCE_SOURCE.into(),
                        observed_at_ms,
                        note: format!(
                            "{} (PID {}) reports PID {parent_pid} as its parent, but that PID now belongs to {} which started {} ms after it. The original parent exited; the newer process is not shown as the parent.",
                            child.name,
                            child.pid(),
                            parent.name,
                            parent_ts - child_ts
                        ),
                        limit: PARENT_EVIDENCE_LIMIT.into(),
                        technical_detail: Some(format!(
                            "reported_ppid={parent_pid}; parent_minus_child_ms={}",
                            parent_ts - child_ts
                        )),
                    },
                })
            } else if delta.abs() <= TIMESTAMP_TOLERANCE_MS {
                Some(ParentLinkSummary {
                    reported_ppid: parent_pid,
                    parent_key: Some(parent.key),
                    parent_name: Some(parent.name.clone()),
                    state: RelationState::Inferred,
                    inference: Some(InferenceReason::TimestampsTooClose),
                    evidence: Evidence {
                        source: PARENT_EVIDENCE_SOURCE.into(),
                        observed_at_ms,
                        note: format!(
                            "{} (PID {}) and its reported parent {} (PID {parent_pid}) started within {} ms of each other. Their order cannot be confirmed, so this link is inferred.",
                            child.name,
                            child.pid(),
                            parent.name,
                            delta.abs()
                        ),
                        limit: PARENT_EVIDENCE_LIMIT.into(),
                        technical_detail: Some(format!(
                            "reported_ppid={parent_pid}; child_minus_parent_ms={delta}"
                        )),
                    },
                })
            } else {
                Some(ParentLinkSummary {
                    reported_ppid: parent_pid,
                    parent_key: Some(parent.key),
                    parent_name: Some(parent.name.clone()),
                    state: RelationState::ReportedByWindows,
                    inference: None,
                    evidence: Evidence {
                        source: PARENT_EVIDENCE_SOURCE.into(),
                        observed_at_ms,
                        note: format!(
                            "Windows reports {} (PID {parent_pid}) as the parent of {} (PID {}). The reported parent started {} ms before this process.",
                            parent.name,
                            child.name,
                            child.pid(),
                            delta
                        ),
                        limit: PARENT_EVIDENCE_LIMIT.into(),
                        technical_detail: Some(format!(
                            "reported_ppid={parent_pid}; child_minus_parent_ms={delta}"
                        )),
                    },
                })
            }
        }
        _ => Some(ParentLinkSummary {
            reported_ppid: parent_pid,
            parent_key: Some(parent.key),
            parent_name: Some(parent.name.clone()),
            state: RelationState::Inferred,
            inference: Some(InferenceReason::TimestampsUnavailable),
            evidence: Evidence {
                source: PARENT_EVIDENCE_SOURCE.into(),
                observed_at_ms,
                note: format!(
                    "The creation time of {} (PID {}) or its reported parent {} (PID {parent_pid}) is unavailable. Parent order cannot be verified, so this link is inferred.",
                    child.name,
                    child.pid(),
                    parent.name
                ),
                limit: PARENT_EVIDENCE_LIMIT.into(),
                technical_detail: Some(format!(
                    "reported_ppid={parent_pid}; status=timestamps_unavailable"
                )),
            },
        }),
    }
}
