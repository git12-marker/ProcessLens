//! Availability wrappers, evidence metadata, and relationship state vocabulary.
//!
//! Unavailable data is never represented as `0`, an empty string, or a silent
//! default; it always carries an explicit [`UnavailableReason`].

use serde::{Deserialize, Serialize};

/// Unix time in milliseconds (UTC).
pub type TimestampMs = i64;

/// Two creation timestamps within this window are treated as too close to
/// reliably order parent vs. child.
pub const TIMESTAMP_TOLERANCE_MS: i64 = 1_000;

/// Value that is either available or explicitly unavailable with a reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "value", rename_all = "camelCase")]
pub enum Field<T> {
    Available(T),
    Unavailable(UnavailableReason),
}

impl<T> Field<T> {
    /// Returns `true` if a value was successfully observed.
    pub fn is_available(&self) -> bool {
        matches!(self, Field::Available(_))
    }

    /// Borrows the inner value while preserving the unavailable reason.
    pub fn as_ref(&self) -> Field<&T> {
        match self {
            Field::Available(value) => Field::Available(value),
            Field::Unavailable(reason) => Field::Unavailable(*reason),
        }
    }

    /// Converts this field into `Option<T>`, discarding the unavailable reason.
    pub fn ok(self) -> Option<T> {
        match self {
            Field::Available(value) => Some(value),
            Field::Unavailable(_) => None,
        }
    }

    /// Transforms the inner value when available, leaving unavailable reasons intact.
    pub fn map<U, F: FnOnce(T) -> U>(self, f: F) -> Field<U> {
        match self {
            Field::Available(value) => Field::Available(f(value)),
            Field::Unavailable(reason) => Field::Unavailable(reason),
        }
    }
}

/// Structured reason explaining why a field or resource could not be observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "reason", content = "code", rename_all = "camelCase")]
pub enum UnavailableReason {
    AccessDenied,
    ProtectedProcess,
    ProcessExited,
    RequiresAdmin,
    AwaitingNextSample,
    NotCollectedInThisVersion,
    NotSupportedOnThisSystem,
    MonitoringDisabled,
    Timeout,
    ChainNotCached,
    OsError(u32),
}

impl UnavailableReason {
    /// Plain-language explanation suitable for direct display in the UI.
    pub fn plain_text(&self) -> String {
        match self {
            UnavailableReason::AccessDenied => {
                "Not visible: access denied (the process may run elevated or as another user)"
                    .into()
            }
            UnavailableReason::ProtectedProcess => {
                "Not visible: Windows protects this process from inspection".into()
            }
            UnavailableReason::ProcessExited => "Not available: the process exited".into(),
            UnavailableReason::RequiresAdmin => {
                "Not visible: administrator privileges are required".into()
            }
            UnavailableReason::AwaitingNextSample => {
                "Not yet observable: waiting for a second sample".into()
            }
            UnavailableReason::NotCollectedInThisVersion => {
                "Not collected in ProcessLens v0.2.0-alpha.1".into()
            }
            UnavailableReason::NotSupportedOnThisSystem => {
                "Not supported on this Windows system".into()
            }
            UnavailableReason::MonitoringDisabled => {
                "Not collected: monitoring is currently disabled".into()
            }
            UnavailableReason::Timeout => "Not available: the inspection timed out".into(),
            UnavailableReason::ChainNotCached => {
                "Not verified offline: certificate chain is not in the local cache".into()
            }
            UnavailableReason::OsError(code) => format!("Not available: Windows error {code}"),
        }
    }

    /// Returns the underlying OS error code, if any.
    pub fn technical_code(&self) -> Option<u32> {
        match self {
            UnavailableReason::OsError(code) => Some(*code),
            _ => None,
        }
    }
}

/// Provenance and honesty metadata attached to every relationship or hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub source: String,
    pub observed_at_ms: TimestampMs,
    pub note: String,
    pub limit: String,
    pub technical_detail: Option<String>,
}

/// How strongly a relationship is supported by the snapshot data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RelationState {
    ReportedByWindows,
    Inferred,
    Unavailable,
}

impl RelationState {
    /// Short human-readable badge label.
    pub fn label(&self) -> &'static str {
        match self {
            RelationState::ReportedByWindows => "Reported by Windows",
            RelationState::Inferred => "Inferred",
            RelationState::Unavailable => "Unavailable",
        }
    }
}

/// Specific reason a relationship is marked [`RelationState::Inferred`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InferenceReason {
    ParentExited,
    PidReused,
    TimestampsTooClose,
    TimestampsUnavailable,
    CycleDetected,
    StaleObservation,
}

impl InferenceReason {
    /// Concise label suitable for edge badges and summaries.
    pub fn short_label(&self) -> &'static str {
        match self {
            InferenceReason::ParentExited => "parent exited",
            InferenceReason::PidReused => "PID was reused",
            InferenceReason::TimestampsTooClose => "timestamps too close",
            InferenceReason::TimestampsUnavailable => "creation time unavailable",
            InferenceReason::CycleDetected => "cycle detected",
            InferenceReason::StaleObservation => "stale observation",
        }
    }
}
