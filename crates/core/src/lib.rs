//! Pure, privacy-first domain logic for ProcessLens v0.1.0.
//!
//! Contains zero unsafe code, zero OS calls, zero threads, and zero I/O.

#![forbid(unsafe_code)]

pub mod availability;
pub mod detail;
pub mod identity;
pub mod inspector;
pub mod roadmap;
pub mod tree;

pub use availability::{
    Evidence, Field, InferenceReason, RelationState, TIMESTAMP_TOLERANCE_MS, TimestampMs,
    UnavailableReason,
};
pub use detail::{
    ElevationLevel, EndpointList, FileMetadata, ModuleEntry, ModuleList, NetProtocol,
    NetworkEndpoint, ParentLinkSummary, QuickDetail, ServiceEntry, ServiceList, SignatureInfo,
    SignatureStatus,
};
pub use identity::{
    AccessStatus, CPU_DELTA_DEADBAND, CpuTracker, MEMORY_DELTA_DEADBAND_BYTES, MetricDelta,
    ProcessKey, ProcessRecord, RemovedRow, SnapshotDiff, cpu_percent, diff_rows,
};
pub use inspector::{Capabilities, MockInspector, SystemInspector};
pub use roadmap::{
    DEFAULT_ANCESTOR_DEPTH, DEFAULT_MAX_CHILDREN, HubKind, HubPreviewItem, HubState, LaunchFacts,
    MAX_HUB_PREVIEW_ITEMS, NodeKind, NodeRole, ResourceHub, RoadmapEdge, RoadmapError,
    RoadmapInputs, RoadmapMode, RoadmapModel, RoadmapNode, RoadmapOptions, build_roadmap,
};
pub use tree::{
    PARENT_EVIDENCE_LIMIT, PARENT_EVIDENCE_SOURCE, build_children_index, build_pid_index,
    classify_parent_link,
};
