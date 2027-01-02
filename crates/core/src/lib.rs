//! Pure, privacy-first domain logic for ProcessLens v0.2.0-alpha.1.
//!
//! Contains zero unsafe code, zero OS calls, zero threads, and zero I/O.

#![forbid(unsafe_code)]

pub mod availability;
pub mod compare;
pub mod detail;
pub mod explorer;
pub mod format;
pub mod glossary;
pub mod highlight;
pub mod history;
pub mod identity;
pub mod inspector;
pub mod layout;
pub mod roadmap;
pub mod roadmap_runtime;
pub mod settings;
pub mod tree;

pub use availability::{
    Evidence, Field, InferenceReason, RelationState, TIMESTAMP_TOLERANCE_MS, TimestampMs,
    UnavailableReason,
};
pub use compare::{
    ByteDelta, ChangeFlags, CompareFilter, CompareSortColumn, CompareSortDirection, CompareTarget,
    ComparisonRow, ComparisonSummary, CpuDelta, MAX_SNAPSHOT_LABEL_CHARS, MAX_SNAPSHOTS,
    MAX_TOTAL_SNAPSHOT_RECORDS, MemoryBasisSummary, ProcessSnapshot, SignedDelta,
    SnapshotComparison, SnapshotId, SnapshotSource, SnapshotStore, SnapshotStoreError,
    compare_snapshots, filter_and_sort_comparison_rows, format_signed_bytes, format_signed_cpu,
};
pub use detail::{
    ElevationLevel, EndpointList, FileMetadata, ModuleEntry, ModuleList, NetProtocol,
    NetworkEndpoint, ParentLinkSummary, QuickDetail, ServiceEntry, ServiceList, SignatureInfo,
    SignatureStatus,
};
pub use explorer::{
    DiffApplyResult, ExplorerCounts, FamilyRollup, ORPHAN_GROUP_ID, QuickFilter, SortColumn,
    SortDirection, TableDisplayRow, TreeRollupMap, apply_diff_to_map, compute_tree_rollups,
    default_sort_direction, pick_initial_selection, project_explorer_rows,
    project_explorer_with_rollups,
};
pub use format::{
    elevation_label, format_base_address, format_bytes, format_cpu, inference_label,
    signature_status_label, state_label, unavailable_text,
};
pub use glossary::{GLOSSARY_ENTRIES, GlossaryEntry, filter_glossary};
pub use highlight::{
    RelationshipGraph, RelationshipHighlight, build_relationship_graph,
    compute_relationship_highlight, resolve_highlight_anchor,
};
pub use history::{
    HistoryEventFlags, HistoryFilter, MAX_EXITED_SERIES, MAX_HISTORY_EVENTS, MAX_LIVE_SERIES,
    MemorySeriesBasis, MetricSample, MetricSeriesStore, ProcessEventLog, ProcessHistoryEvent,
    ProcessMetricSeries, SPARKLINE_WINDOW, filter_history_events, format_elapsed_duration,
};
pub use identity::{
    AccessStatus, CPU_DELTA_DEADBAND, CpuTracker, MEMORY_DELTA_DEADBAND_BYTES, MetricDelta,
    ProcessKey, ProcessRecord, RemovedRow, SnapshotDiff, cpu_percent, diff_rows,
};
pub use inspector::{Capabilities, MockInspector, SystemInspector};
pub use layout::{
    GraphLayoutMode, LayoutBounds, LayoutColumns, LayoutEdge, LayoutFilters, LayoutNode,
    LayoutNodeKind, LayoutOptions, LayoutRegion, LayoutResult, layout_constants, layout_roadmap,
};
pub use roadmap::{
    DEFAULT_ANCESTOR_DEPTH, DEFAULT_MAX_CHILDREN, HubKind, HubPreviewItem, HubState, LaunchFacts,
    MAX_HUB_PREVIEW_ITEMS, NodeKind, NodeRole, ResourceHub, RoadmapEdge, RoadmapError,
    RoadmapInputs, RoadmapMode, RoadmapModel, RoadmapNode, RoadmapOptions, build_roadmap,
};
pub use roadmap_runtime::{
    NodeSearchMatch, ROADMAP_LRU_CAP, RoadmapCache, TickRoadmapOutcome, WhyTarget,
    apply_tick_to_roadmap, get_edge_by_id, get_node_by_id, search_roadmap_nodes,
};
pub use settings::{
    AppSettings, DEFAULT_INSPECTOR_WIDTH_PX, DensitySetting, GraphPreferences, GraphViewMode,
    MAX_ANCESTOR_DEPTH, MAX_INSPECTOR_WIDTH_PX, MAX_REFRESH_INTERVAL_MS, MIN_ANCESTOR_DEPTH,
    MIN_INSPECTOR_WIDTH_PX, MIN_REFRESH_INTERVAL_MS, SensitiveKind, SettingsError, ThemeSetting,
    mask_sensitive,
};
pub use tree::{
    PARENT_EVIDENCE_LIMIT, PARENT_EVIDENCE_SOURCE, build_children_index, build_pid_index,
    classify_parent_link,
};
