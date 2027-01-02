# crates/core/src

## Overview
Platform-independent Rust domain library (`processlens-core`) with zero OS calls, zero threads, and zero I/O. Defines process identity, explicit availability/evidence types, snapshot diffing, CPU tracking, parent-link classification, Explorer projection, Process Graph layout/highlighting/runtime caching, settings validation, display formatting, glossary entries, and the `SystemInspector` trait with `MockInspector`.

## Interface
- `[Cargo.toml:processlens-core]` Depends only on `serde` (`derive`) and `thiserror = "2"` (dev-dependency: `serde_json = "1"`).
- `[lib.rs:#![forbid(unsafe_code)]]` Exposes 15 modules (`availability`, `compare`, `detail`, `explorer`, `format`, `glossary`, `highlight`, `history`, `identity`, `inspector`, `layout`, `roadmap`, `roadmap_runtime`, `settings`, `tree`) and re-exports their public types, constants, and functions at the crate root.
- `[compare.rs]` `SnapshotStore` (`MAX_SNAPSHOTS = 8`, `MAX_TOTAL_SNAPSHOT_RECORDS = 4_000`, `MAX_SNAPSHOT_LABEL_CHARS = 48`), `ChangeFlags`, `SignedDelta`, `MemoryBasisSummary`, `compare_snapshots`, `filter_and_sort_comparison_rows`.
- `[history.rs]` `ProcessEventLog` (`MAX_HISTORY_EVENTS = 1_000`), `HistoryEventFlags`, `HistoryFilter`, `filter_history_events`, `MetricSeriesStore` (`SPARKLINE_WINDOW = 60`, `MAX_LIVE_SERIES = 1_024`, `MAX_EXITED_SERIES = 128`), `MemorySeriesBasis`, `format_elapsed_duration`.
- `[availability.rs]` `TimestampMs` (`i64`), `TIMESTAMP_TOLERANCE_MS` (`1_000`), `Field<T>` (`Available(T)` | `Unavailable(UnavailableReason)`), `UnavailableReason` (11 variants including `OsError(u32)` with `plain_text`, `technical_code`), `Evidence`, `RelationState` (`ReportedByWindows`, `Inferred`, `Unavailable`), `InferenceReason` (6 variants with `short_label`).
- `[detail.rs]` `ElevationLevel`, `FileMetadata`, `SignatureStatus`, `SignatureInfo`, `ParentLinkSummary`, `QuickDetail`, `ModuleEntry`, `ModuleList`, `NetProtocol`, `NetworkEndpoint`, `EndpointList`, `ServiceEntry`, `ServiceList`.
- `[explorer.rs]` `DiffApplyResult`, `ExplorerCounts`, `FamilyRollup`, `TreeRollupMap`, `ORPHAN_GROUP_ID`, `QuickFilter`, `SortColumn`, `SortDirection`, `TableDisplayRow`, `apply_diff_to_map`, `compute_tree_rollups`, `default_sort_direction`, `pick_initial_selection`, `project_explorer_rows`, `project_explorer_with_rollups` (iterative stack traversal and `O(N)` post-order spanning-forest rollups for deep chains and cycles).
- `[format.rs]` Pure display formatting helpers (`format_bytes`, `format_cpu`, `format_base_address`, `state_label`, `inference_label`, `elevation_label`, `signature_status_label`, `unavailable_text`).
- `[glossary.rs]` `GlossaryEntry`, `GLOSSARY_ENTRIES` (20 entries), and `filter_glossary`.
- `[highlight.rs]` `RelationshipGraph`, `RelationshipHighlight`, `build_relationship_graph`, `compute_relationship_highlight`, `resolve_highlight_anchor`.
- `[identity.rs]` `CPU_DELTA_DEADBAND` (`0.05`), `MEMORY_DELTA_DEADBAND_BYTES` (`4_096`), `ProcessKey`, `AccessStatus`, `ProcessRecord`, `RemovedRow`, `MetricDelta`, `SnapshotDiff`, `diff_rows`, `cpu_percent`, `CpuTracker`.
- `[inspector.rs]` `Capabilities`, `SystemInspector: Send + Sync`, `MockInspector` (builder methods, `records`, `synthetic_fixture`, `large_synthetic_fixture`).
- `[layout.rs]` `GraphLayoutMode` (`Standard`, `Crescent`), `LayoutBounds`, `LayoutColumns`, `LayoutEdge`, `LayoutFilters`, `LayoutNode`, `LayoutNodeKind`, `LayoutOptions`, `LayoutRegion`, `LayoutResult`, `layout_constants`, `layout_roadmap`.
- `[roadmap.rs]` `DEFAULT_ANCESTOR_DEPTH` (`5`), `DEFAULT_MAX_CHILDREN` (`8`), `MAX_HUB_PREVIEW_ITEMS` (`12`), `RoadmapMode`, `RoadmapOptions`, `NodeKind`, `NodeRole`, `HubKind`, `HubState`, `HubPreviewItem`, `ResourceHub<T>`, `RoadmapNode`, `RoadmapEdge`, `LaunchFacts`, `RoadmapModel`, `RoadmapError`, `RoadmapInputs`, `build_roadmap`.
- `[roadmap_runtime.rs]` `ROADMAP_LRU_CAP` (`10`), `RoadmapCache`, `TickRoadmapOutcome`, `WhyTarget`, `NodeSearchMatch`, `apply_tick_to_roadmap`, `get_node_by_id`, `get_edge_by_id`, `search_roadmap_nodes` (matches nodes, hub headers, and full hub/overflow item lists with `hide_sensitive` masking).
- `[settings.rs]` `ThemeSetting`, `DensitySetting`, `GraphViewMode` (`Canvas`, `Outline`), `GraphPreferences`, `AppSettings` (camelCase schema with `skip_serializing_if = "GraphPreferences::is_default"` for backwards compatibility), `SettingsError`, `MIN/MAX/DEFAULT_INSPECTOR_WIDTH_PX` (`300`/`520`/`380`), `MIN/MAX_ANCESTOR_DEPTH`, `MIN/MAX_REFRESH_INTERVAL_MS`, `SensitiveKind`, `mask_sensitive`.
- `[tree.rs]` `PARENT_EVIDENCE_SOURCE`, `PARENT_EVIDENCE_LIMIT`, `build_pid_index`, `build_children_index`, `classify_parent_link`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` Zero `unsafe` code is permitted anywhere in `processlens-core`.
- `[availability.rs:Field<T>]` Unavailable values are represented explicitly as `Field::Unavailable(UnavailableReason)` rather than `0`, empty strings, or silent defaults.
- `[availability.rs:UnavailableReason::plain_text]` / `[glossary.rs:GLOSSARY_ENTRIES]` / `[roadmap.rs:build_roadmap]` / `[lib.rs]` In-app version strings align on `"v0.2.0-alpha.1"`.
- `[identity.rs:ProcessKey::id]` Formats verified keys as `"{pid}:{ts}"` and unverified keys (`creation_time_ms == None`) as `"{pid}:unknown"`; `creation_time_ms` and `ProcessRecord::identity_verified` use `#[serde(default)]`.
- `[identity.rs:diff_rows]` Keys rows by `key.id()`. Emits unverified keys whose `name` or `ppid` changed as `removed` + `added`. Applies `CPU_DELTA_DEADBAND` (`0.05`, NaN-safe) and `MEMORY_DELTA_DEADBAND_BYTES` (`4_096`); `topology_changed` takes precedence over `metrics_updated`. Outputs are deterministically sorted.
- `[identity.rs:cpu_percent]` Returns `None` when `delta_wall_ms <= 0` or `logical_cpus == 0`; clamps percentage to `[0.0, 100.0]`.
- `[identity.rs:CpuTracker::update]` Returns `Unavailable(AccessDenied)` without inserting unverified keys; returns `Unavailable(AwaitingNextSample)` on first sample or `delta_wall <= 0` (resetting baseline on negative clock step, preserving on zero); uses `saturating_sub` on CPU deltas.
- `[explorer.rs:project_explorer_rows]` Traverses parent-child trees iteratively with an explicit stack so deep chains and disconnected cycles cannot overflow the call stack.
- `[tree.rs:build_pid_index]` Keeps the first slice index on duplicate PIDs; `[tree.rs:build_children_index]` excludes `ppid == 0`.
- `[tree.rs:classify_parent_link]` Returns `None` for `ppid == 0 || ppid == child.pid()`. Classifies missing parent (`ParentExited`), missing creation time (`TimestampsUnavailable`), `parent_ts - child_ts > TIMESTAMP_TOLERANCE_MS` (`PidReused`), `|child_ts - parent_ts| <= TIMESTAMP_TOLERANCE_MS` (`TimestampsTooClose`), and `child_ts - parent_ts > TIMESTAMP_TOLERANCE_MS` (`ReportedByWindows`).
- `[roadmap.rs:RoadmapOptions::sanitized]` Clamps `ancestor_depth` to `1..=32` and `max_children` to `1..=24`.
- `[roadmap.rs:build_roadmap]` Returns `Err(RoadmapError::FocusNotFound)` if `focus_key` is absent from `records`. Walks ancestors nearest-first up to `ancestor_depth` with cycle guard `visited_pids` (seeded with `focus.pid()`); emits a single `MissingParent` ghost node on unmatched ancestor links and stops. Filters out self-children, visited PIDs, and reused-PPID children (`focus_ts - child_ts > TIMESTAMP_TOLERANCE_MS`), sorts deterministically, caps direct children at `max_children` (putting extras into `overflow_children`), and caps `ResourceHub::preview_items` at `MAX_HUB_PREVIEW_ITEMS` (`12`) while preserving full `items`.
- `[settings.rs:AppSettings]` Default `graph` preferences are omitted during serialization (`skip_serializing_if = "GraphPreferences::is_default"`) and default cleanly on deserialization of older `settings.json` files; `validate()` enforces refresh interval, ancestor depth, and inspector width bounds.
- `[inspector.rs:MockInspector]` Missing entries return `Unavailable(AccessDenied)` for modules/endpoints/services and `Unavailable(ChainNotCached)` for `verify_signature`; `fallback_detail` maps missing or exited records to `ProcessExited`, else `AccessDenied`.

## Side Effects
- `[identity.rs:CpuTracker::update]` Mutates in-memory `self.last` `HashMap` for verified keys only.
- `[identity.rs:CpuTracker::retain_keys]` Removes entries from in-memory `self.last` not present in the supplied `BTreeSet`.
- `[roadmap_runtime.rs:RoadmapCache]` Maintains an in-memory bounded LRU cache of `RoadmapModel` instances.

## Verification
- Run: `cargo test -p processlens-core`
