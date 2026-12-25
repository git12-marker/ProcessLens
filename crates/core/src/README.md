# crates/core/src

## Overview
Platform-independent Rust domain library (`processlens-core`) with zero OS calls, zero threads, and zero I/O. Defines process identity, explicit availability/evidence types, snapshot diffing, CPU tracking, parent-link classification, the `SystemInspector` trait with `MockInspector`, and the Process Graph (`RoadmapModel`) builder.

## Interface
- `[Cargo.toml:processlens-core]` Depends only on `serde` (`derive`) and `thiserror = "2"` (dev-dependency: `serde_json = "1"`).
- `[lib.rs:#![forbid(unsafe_code)]]` Exposes `pub mod availability, detail, identity, inspector, roadmap, tree` and re-exports their public types, constants, and functions at the crate root.
- `[availability.rs]` `TimestampMs` (`i64`), `TIMESTAMP_TOLERANCE_MS` (`1_000`), `Field<T>` (`Available(T)` | `Unavailable(UnavailableReason)` with `is_available`, `as_ref`, `ok`, `map`), `UnavailableReason` (11 variants including `OsError(u32)` with `plain_text`, `technical_code`), `Evidence`, `RelationState` (`ReportedByWindows`, `Inferred`, `Unavailable` with `label`), `InferenceReason` (6 variants with `short_label`).
- `[detail.rs]` `ElevationLevel`, `FileMetadata`, `SignatureStatus`, `SignatureInfo`, `ParentLinkSummary`, `QuickDetail`, `ModuleEntry`, `ModuleList`, `NetProtocol`, `NetworkEndpoint`, `EndpointList`, `ServiceEntry`, `ServiceList`.
- `[identity.rs]` `CPU_DELTA_DEADBAND` (`0.05`), `MEMORY_DELTA_DEADBAND_BYTES` (`4_096`), `ProcessKey` (`id`, `is_verified`), `AccessStatus`, `ProcessRecord` (`pid`), `RemovedRow`, `MetricDelta`, `SnapshotDiff` (`is_empty`), `diff_rows`, `cpu_percent`, `CpuTracker` (`new`, `update`, `retain_keys`, `len`, `is_empty`).
- `[inspector.rs]` `Capabilities`, `SystemInspector: Send + Sync` trait (`capabilities`, `sample_processes`, `quick_detail`, `modules`, `network_endpoints`, `services`, `verify_signature`), `MockInspector` (builder methods, `records`, `synthetic_fixture`, `large_synthetic_fixture`).
- `[tree.rs]` `PARENT_EVIDENCE_SOURCE`, `PARENT_EVIDENCE_LIMIT`, `build_pid_index`, `build_children_index`, `classify_parent_link`.
- `[roadmap.rs]` `DEFAULT_ANCESTOR_DEPTH` (`5`), `DEFAULT_MAX_CHILDREN` (`8`), `MAX_HUB_PREVIEW_ITEMS` (`12`), `RoadmapMode` (`Live`, `Paused`, `Historical`), `RoadmapOptions` (`sanitized`), `NodeKind`, `NodeRole`, `HubKind`, `HubState`, `HubPreviewItem`, `ResourceHub<T>`, `RoadmapNode`, `RoadmapEdge`, `LaunchFacts`, `RoadmapModel`, `RoadmapError::FocusNotFound`, `RoadmapInputs`, `build_roadmap`.

## Invariants
- `[lib.rs:#![forbid(unsafe_code)]]` Zero `unsafe` code is permitted anywhere in `processlens-core`.
- `[availability.rs:Field<T>]` Unavailable values are represented explicitly as `Field::Unavailable(UnavailableReason)` rather than `0`, empty strings, or silent defaults.
- `[availability.rs:UnavailableReason::plain_text]` / `[roadmap.rs:build_roadmap]` `NotCollectedInThisVersion::plain_text()`, `limits`, and `lib.rs` doc comment align on `"v0.1.2"`.
- `[identity.rs:ProcessKey::id]` Formats verified keys as `"{pid}:{ts}"` and unverified keys (`creation_time_ms == None`) as `"{pid}:unknown"`; `creation_time_ms` and `ProcessRecord::identity_verified` use `#[serde(default)]`.
- `[identity.rs:diff_rows]` Keys rows by `key.id()`. Emits unverified keys whose `name` or `ppid` changed as `removed` + `added`. Applies `CPU_DELTA_DEADBAND` (`0.05`, NaN-safe) and `MEMORY_DELTA_DEADBAND_BYTES` (`4_096`); `topology_changed` takes precedence over `metrics_updated`. Outputs are deterministically sorted.
- `[identity.rs:cpu_percent]` Returns `None` when `delta_wall_ms <= 0` or `logical_cpus == 0`; clamps percentage to `[0.0, 100.0]`.
- `[identity.rs:CpuTracker::update]` Returns `Unavailable(AccessDenied)` without inserting unverified keys; returns `Unavailable(AwaitingNextSample)` on first sample or `delta_wall <= 0` (resetting baseline on negative clock step, preserving on zero); uses `saturating_sub` on CPU deltas.
- `[tree.rs:build_pid_index]` Keeps the first slice index on duplicate PIDs; `[tree.rs:build_children_index]` excludes `ppid == 0`.
- `[tree.rs:classify_parent_link]` Returns `None` for `ppid == 0 || ppid == child.pid()`. Classifies missing parent (`ParentExited`), missing creation time (`TimestampsUnavailable`), `parent_ts - child_ts > TIMESTAMP_TOLERANCE_MS` (`PidReused`), `|child_ts - parent_ts| <= TIMESTAMP_TOLERANCE_MS` (`TimestampsTooClose`), and `child_ts - parent_ts > TIMESTAMP_TOLERANCE_MS` (`ReportedByWindows`).
- `[roadmap.rs:RoadmapOptions::sanitized]` Clamps `ancestor_depth` to `1..=32` and `max_children` to `1..=24`.
- `[roadmap.rs:build_roadmap]` Returns `Err(RoadmapError::FocusNotFound)` if `focus_key` is absent from `records`. Walks ancestors nearest-first up to `ancestor_depth` with cycle guard `visited_pids` (seeded with `focus.pid()`); emits a single `MissingParent` ghost node on unmatched ancestor links and stops. Filters out self-children, visited PIDs, and reused-PPID children (`focus_ts - child_ts > TIMESTAMP_TOLERANCE_MS`), sorts deterministically, caps direct children at `max_children` (putting extras into `overflow_children`), and caps `ResourceHub::preview_items` at `MAX_HUB_PREVIEW_ITEMS` (`12`) while preserving full `items`.
- `[inspector.rs:MockInspector]` Missing entries return `Unavailable(AccessDenied)` for modules/endpoints/services and `Unavailable(ChainNotCached)` for `verify_signature`; `fallback_detail` maps missing or exited records to `ProcessExited`, else `AccessDenied`.

## Side Effects
- `[identity.rs:CpuTracker::update]` Mutates in-memory `self.last` `HashMap` for verified keys only.
- `[identity.rs:CpuTracker::retain_keys]` Removes entries from in-memory `self.last` not present in the supplied `BTreeSet`.

## Verification
- Run: `cargo test -p processlens-core`
