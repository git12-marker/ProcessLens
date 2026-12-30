//! Pure display formatting and label helpers matching v0.1.2 UI semantics.

use crate::availability::{InferenceReason, RelationState, UnavailableReason};
use crate::detail::{ElevationLevel, SignatureStatus};

/// Formats a byte count into human-readable units, or `"—"` when unavailable.
pub fn format_bytes(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return "—".to_string();
    };
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.0} KB");
    }
    let mb = kb / 1024.0;
    if mb < 100.0 {
        return format!("{mb:.1} MB");
    }
    if mb < 1024.0 {
        return format!("{mb:.0} MB");
    }
    let gb = mb / 1024.0;
    format!("{gb:.2} GB")
}

/// Formats a CPU percentage, clamping `>= 100` to `"100%"` and invalid/negative values to `"—"`.
pub fn format_cpu(cpu: Option<f32>) -> String {
    let Some(cpu) = cpu else {
        return "—".to_string();
    };
    if !cpu.is_finite() || cpu < 0.0 {
        return "—".to_string();
    }
    if cpu < 0.05 {
        return "0.0%".to_string();
    }
    if cpu >= 100.0 {
        return "100%".to_string();
    }
    format!("{cpu:.1}%")
}

/// Formats a module base address as uppercase `0x` hex padded to at least 12 hex digits.
pub fn format_base_address(addr: u64) -> String {
    format!("0x{addr:012X}")
}

/// Returns the concise UI label for an [`UnavailableReason`].
pub fn unavailable_text(reason: &UnavailableReason) -> String {
    match reason {
        UnavailableReason::AccessDenied => "Not visible — access denied".to_string(),
        UnavailableReason::ProtectedProcess => "Not visible — protected process".to_string(),
        UnavailableReason::ProcessExited => "Process exited".to_string(),
        UnavailableReason::RequiresAdmin => "Requires administrator".to_string(),
        UnavailableReason::AwaitingNextSample => "Awaiting next sample".to_string(),
        UnavailableReason::NotCollectedInThisVersion => "Not collected in this version".to_string(),
        UnavailableReason::NotSupportedOnThisSystem => "Not supported on this system".to_string(),
        UnavailableReason::MonitoringDisabled => "Monitoring paused".to_string(),
        UnavailableReason::Timeout => "Timed out".to_string(),
        UnavailableReason::ChainNotCached => "Certificate chain not cached offline".to_string(),
        UnavailableReason::OsError(code) => format!("Not visible — OS error ({code})"),
    }
}

/// Returns the concise UI label for an [`InferenceReason`].
pub fn inference_label(reason: InferenceReason) -> &'static str {
    match reason {
        InferenceReason::ParentExited => "parent exited",
        InferenceReason::PidReused => "PID was reused",
        InferenceReason::TimestampsTooClose => "timestamps too close",
        InferenceReason::TimestampsUnavailable => "start times unavailable",
        InferenceReason::CycleDetected => "cycle detected",
        InferenceReason::StaleObservation => "stale observation",
    }
}

/// Returns the display label for a [`RelationState`] and optional [`InferenceReason`].
pub fn state_label(state: RelationState, inference: Option<InferenceReason>) -> String {
    match state {
        RelationState::ReportedByWindows => "Reported by Windows".to_string(),
        RelationState::Inferred => match inference {
            Some(reason) => format!("Inferred — {}", inference_label(reason)),
            None => "Inferred".to_string(),
        },
        RelationState::Unavailable => "Not visible".to_string(),
    }
}

/// Returns the display label for an [`ElevationLevel`].
pub fn elevation_label(level: ElevationLevel) -> &'static str {
    match level {
        ElevationLevel::Limited => "Limited",
        ElevationLevel::Standard => "Standard",
        ElevationLevel::Elevated => "Elevated (admin)",
        ElevationLevel::System => "System",
        ElevationLevel::Unknown => "Unknown",
    }
}

/// Returns the display label for a [`SignatureStatus`].
pub fn signature_status_label(status: SignatureStatus) -> &'static str {
    match status {
        SignatureStatus::EmbeddedVerified => "Signed (embedded)",
        SignatureStatus::NoEmbeddedSignature => "No embedded signature",
        SignatureStatus::UntrustedChain => "Untrusted certificate chain",
        SignatureStatus::Invalid => "Signature invalid",
        SignatureStatus::ChainNotCached => "Could not verify offline",
        SignatureStatus::Unavailable => "Not visible — file unreadable",
    }
}
