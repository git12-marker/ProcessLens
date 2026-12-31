# Native `egui` Parity Rewrite Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a standalone, v0.1.2-parity native Rust (`eframe`/`egui`) desktop app in a new `crates/native` workspace crate while preserving `crates/core`, `crates/windows`, and the existing buildable Tauri/`ui/` app until explicit functional, accessibility, settings-migration, and benchmark parity gates are validated.

**Architecture:** Pure domain logic (`settings`, `format`, `layout`, `highlight`, `explorer`, `roadmap_runtime`, `glossary`) moves out of TypeScript into `#![forbid(unsafe_code)]` `crates/core`. `crates/native` runs an event-driven `eframe`/`egui` (`wgpu` DX12-only + explicit WARP fallback, `accesskit`) UI backed by a Condvar-gated sampler thread and a single pre-execution-cancellable enrichment worker thread, keeping `crates/app` and `ui/` completely untouched throughout migration.

**Tech Stack:** Rust (edition 2024, `resolver = "3"`), `processlens-core`, `processlens-windows`, `eframe` / `egui` / `egui_extras` (`wgpu` DX12-only + `accesskit`), `arboard` (or Win32 clipboard), `image` (PNG decode for embedded logo/icon), `windows 0.101`, `serde` / `serde_json`, PowerShell benchmark harness.

**Spec:** `docs/superpowers/specs/2026-12-30-native-egui-parity-rewrite-design.md`

---

## Global Constraints

- `crates/core`: `#![forbid(unsafe_code)]`, only `serde` + `thiserror` (dev: `serde_json`), zero OS calls, zero threads, zero filesystem I/O; must pass Linux/macOS CI (`cargo clippy -p processlens-core --all-targets -- -D warnings`, `cargo test -p processlens-core`).
- `crates/windows`: Strictly read-only handle rights (`PROCESS_QUERY_LIMITED_INFORMATION` / `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`, `bInheritHandle = false`), offline `WinVerifyTrust` (`WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_UI_NONE | WTD_REVOCATION_CHECK_NONE`), zero polling enrichment on baseline tick — zero behavior/privilege changes in Milestone 1.
- `crates/app` and `ui/`: Untouched and continuously buildable/passing CI throughout Milestone 1 (`cargo test --workspace`, `ui/`: `npm run check && npm test && npm run build`).
- Zero deferred features: NO "Restart app for Administrator", NO "Kill process" / "Kill module", NO 60-tick sparklines, NO Tree CPU/RAM rollups, NO Tauri/`ui/` removal.
- Zero network requests, zero telemetry, zero background updater, zero disk logging of process names/paths/command lines (only local UI preferences in `%APPDATA%\app.processlens.desktop\settings.json`).
- All new crate dependencies must be compatible with `MIT OR Apache-2.0`.
- Target platform: Windows 10 22H2 and Windows 11 (x64, MSVC); headless `windows-latest` CI must pass without a hardware GPU; `ubuntu-latest` CI runs `cargo fmt --check` across the entire workspace.
- Zero idle repaints (`0 repaints/sec` when paused/untouched) and `egui` default `zoom_with_keyboard` (`Ctrl+=`/`Ctrl+-`/`Ctrl+0`) disabled.
- Transactional Settings `Save`/`Cancel` (intentional UX improvement over v0.1.2): visual settings preview immediately and `Cancel`/`Esc` restores prior values; `Save` persists atomically and immediately applies `refreshIntervalMs` (live sampler), `ancestorDepth`, and `showExitedChildren`; `startPaused` applies on next launch.
- Visual parity alone is insufficient: functional behavior, interaction semantics, reliability, and accessibility (including the Task 8 Windows Narrator stop-and-reassess gate) are release-blocking.

## Review Focus

1. **PID reuse mid-session while a process is selected in Explorer or focused/ancestral in Process Graph** — pinned by `explorer_tree_pid_reuse_routes_to_orphans` (Task 3) and `apply_tick_pid_reuse_does_not_merge_identity` (Task 4).
2. **Rapid row selection (20 clicks) while a slow `WinVerifyTrust` or 1,200-module build runs on `processlens-worker`** — pinned by `worker_skips_superseded_jobs_before_execution_and_exits_bounded` (Task 6).
3. **Cancelling Settings after live-previewing visual changes, or loading a custom `10000 ms` interval / unknown future JSON keys** — pinned by `settings_custom_interval_and_unknown_keys` (Task 1), `persistence_migration_matrix` (Task 5), and `settings_cancel_restores_visual_preview_and_save_applies_live` (Task 12).
4. **Pressing `Escape` while typing in the Process Graph search box with a context menu, modal, or node highlight active** — pinned by `escape_precedence_six_levels_including_search_blur` (Task 12).
5. **Hardware DX12 adapter enumeration succeeding while device/surface creation fails (VM/RDP), or Windows `OpenClipboard` contention during copy** — pinned by `wgpu_adapter_fallback_policy` and `clipboard_error_propagates_to_announcement` (Task 5).

---

## File Structure

### `crates/core` (pure, `#![forbid(unsafe_code)]`)
- Create: `crates/core/src/settings.rs` — `ThemeSetting`, `DensitySetting`, `AppSettings` (`#[serde(default)]`), validation, `SensitiveKind`, `mask_sensitive()`.
- Create: `crates/core/src/format.rs` — `format_bytes`, `format_cpu`, `format_base_address`, `unavailable_text`, `inference_label`, `state_label`, `elevation_label`, `signature_status_label`, UTC-to-local formatting traits/helpers.
- Create: `crates/core/src/layout.rs` — 1:1 port of `ui/src/lib/roadmap/layout.ts` (`Standard` & `Crescent`).
- Create: `crates/core/src/highlight.rs` — 1:1 port of `ui/src/lib/roadmap/highlight.ts`.
- Create: `crates/core/src/explorer.rs` — `QuickFilter`, `SortColumn`, `SortDirection`, `TableDisplayRow`, `ORPHAN_GROUP_ID`, `apply_diff_to_map()`, `project_explorer_rows()`.
- Create: `crates/core/src/roadmap_runtime.rs` — `RoadmapCache` (LRU 10), `apply_tick_to_roadmap()` (wiring `show_exited_children`), `get_node_by_id()`, `get_edge_by_id()`, `search_roadmap_nodes()`.
- Create: `crates/core/src/glossary.rs` — All 20 `GlossaryEntry` definitions + `filter_glossary()`.
- Create: `crates/core/tests/fixtures/settings_v012.json` — Verbatim v0.1.2 `SettingsDto` fixture.
- Create: `crates/core/tests/parity_core_tests.rs` — Unit & parity tests for Tasks 1–4.
- Modify: `crates/core/src/lib.rs` — Declare and re-export new modules.

### `crates/native` (new workspace binary crate)
- Modify: `Cargo.toml` — Add `"crates/native"` to workspace `members`.
- Create: `crates/native/Cargo.toml` — `[[bin]] name = "processlens-native"`, trimmed `eframe`/`egui`/`egui_extras`, `processlens-core`, Windows-only `processlens-windows` & `windows = "0.101"`.
- Create: `crates/native/src/main.rs` — CLI flags (`--mock`, `--diagnostics`, `--bench-exit-after`), `eframe::run_native`, DX12 + explicit WARP fallback, window icon, `zoom_with_keyboard = false`.
- Create: `crates/native/src/os.rs` — Windows `%APPDATA%` path resolution, `AppsUseLightTheme`, `SPI_GETCLIENTAREAANIMATION`, local timezone conversion, `Result`-checked clipboard (`arboard` / Win32).
- Create: `crates/native/src/persistence.rs` — Atomic unique-temp + `ReplaceFileW`/`MoveFileExW` `settings.json` load/save/reset.
- Create: `crates/native/src/demo_mock.rs` — Dynamic `DemoMockInspector` wrapping `ui/src/lib/mockData.ts` scenarios for `--mock`.
- Create: `crates/native/src/backend.rs` — `processlens-sampler` Condvar thread, `processlens-worker` single thread with pre-execution `AtomicU64` gen-token skip & bounded exit join, coalesced diffs, repaint/timing diagnostics.
- Create: `crates/native/src/theme.rs` — `ThemeTokens` (exact `tokens.css` Dark/Light values), static Windows font chain (`segoeui.ttf`/`segoeuib.ttf`, `CascadiaMono.ttf`→`consola.ttf`, lazy Unicode fallback), density metrics, custom card/pill/chip/badge helpers.
- Create: `crates/native/src/icons.rs` — 38 crisp vector `Painter` icons matching `Icon.svelte`.
- Create: `crates/native/src/a11y.rs` — Custom `accesskit::Node` patching helpers for `TableBuilder` (`Table`/`Row`/`Cell`/`ColumnHeader`/sort/row-count/selected) and `Live::Polite` discrete announcer.
- Create: `crates/native/src/shortcuts.rs` — Global shortcut state machine, modal suppression, and 6-level `Escape` precedence router.
- Create: `crates/native/src/app.rs` — `ProcessLensApp` implementing `eframe::App`, state wiring, per-`ProcessKey` signature cache, transactional Settings state, repaint discipline.
- Create: `crates/native/src/views/mod.rs` — View module exports.
- Create: `crates/native/src/views/top_bar.rs` — Logo mark, view tabs, `No network` pill, theme toggle, Glossary/Shortcuts/Settings buttons.
- Create: `crates/native/src/views/status_bar.rs` — Process count, Live/Paused pill, privilege label, Hide-sensitive toggle, `v0.1.2`.
- Create: `crates/native/src/views/explorer.rs` — Toolbar, quick filters, virtualized `TableBuilder` + AccessKit patching, resizable split.
- Create: `crates/native/src/views/explorer_details.rs` — Metric cards, Identity & Origin (exact `ProcessKey` parent jump), Command line, offline Verify/retry, unverified File Metadata, pinned exited banner.
- Create: `crates/native/src/views/process_graph.rs` — 2-bar header, breadcrumbs, search popover w/ Reveal, layout/view toggles, context strip, historical banner, narrow-window `< 1200 px` depth cap.
- Create: `crates/native/src/views/graph_outline.rs` — Accessible card-based Outline view.
- Create: `crates/native/src/views/graph_inspector.rs` — Resizable 5-tab virtualized (`44 px` rows) Inspector, `svchost` notice, Launch Facts, per-`ProcessKey` Verify sig/retry.
- Create: `crates/native/src/views/graph_canvas.rs` — Custom `Painter` canvas: dual dot grid, column headers, flattened solid/dashed/dotted Bézier edges + arrowheads + hover dash + hit testing + edge label pill, 7 node card kinds, hover/select dimming, 200 ms animated `fitView`, floating node toolbar, `178×112` minimap, vertical controls, right-click & `Shift+F10` context menu, hint banner, legend bar.
- Create: `crates/native/src/views/overlays.rs` — `WhyPanel` modal (with focus return), transactional `SettingsModal`, `ShortcutsModal`, `GlossaryDrawer`.

### Benchmarks & Parity Sign-Off
- Create: `scripts/bench-native-vs-tauri.ps1` — Repeatable side-by-side Windows benchmark script matching `docs/phase1.1/PERFORMANCE_REPORT.md` methodology.
- Create: `docs/benchmarks/native-egui-vs-tauri.md` — Recorded benchmark results & budget comparison.
- Create: `docs/benchmarks/native-parity-checklist.md` — Verified §7 parity checklist, Task 8 & Task 14 Narrator/Accessibility Insights notes, 100%–200% DPI checks, and WARP check.

---

## Stage 1 — Pure Core Domain Ports (`crates/core`)

### Task 1: Pure Settings Schema, Validation, Masking & Formatting/Label Helpers

**Files:**
- Create: `crates/core/src/settings.rs`
- Create: `crates/core/src/format.rs`
- Create: `crates/core/tests/fixtures/settings_v012.json`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/parity_core_tests.rs`

**Interfaces:**
- Consumes: `crate::availability::{InferenceReason, RelationState, TimestampMs, UnavailableReason}`, `crate::detail::{ElevationLevel, SignatureStatus}`
- Produces:
  - `pub const MIN_REFRESH_INTERVAL_MS: u32 = 500;`, `MAX_REFRESH_INTERVAL_MS: u32 = 60_000;`, `MIN_ANCESTOR_DEPTH: usize = 3;`, `MAX_ANCESTOR_DEPTH: usize = 10;`
  - `pub enum ThemeSetting { Dark, Light, System }` (camelCase serde, default `Dark`)
  - `pub enum DensitySetting { Compact, Comfortable }` (camelCase serde, default `Compact`)
  - `pub struct AppSettings { pub theme: ThemeSetting, pub density: DensitySetting, pub reduce_motion: bool, pub refresh_interval_ms: Option<u32>, pub start_paused: bool, pub ancestor_depth: usize, pub show_exited_children: bool, pub hide_sensitive_values: bool }` (`#[serde(default, rename_all = "camelCase")]`, default matches `crates/app/src/dto.rs::SettingsDto`)
  - `pub enum SettingsError { InvalidInterval(u32), InvalidAncestorDepth(usize) }`
  - `impl AppSettings { pub fn validate(&self) -> Result<(), SettingsError> }`
  - `pub enum SensitiveKind { Path, Command, User }`
  - `pub fn mask_sensitive(input: &str, kind: SensitiveKind, hide: bool) -> String`
  - `pub fn format_bytes(bytes: Option<u64>) -> String`
  - `pub fn format_cpu(cpu: Option<f32>) -> String`
  - `pub fn format_base_address(addr: u64) -> String`
  - `pub fn unavailable_text(reason: &UnavailableReason) -> String`
  - `pub fn inference_label(reason: InferenceReason) -> &'static str`
  - `pub fn state_label(state: RelationState, inference: Option<InferenceReason>) -> String`
  - `pub fn elevation_label(level: ElevationLevel) -> &'static str`
  - `pub fn signature_status_label(status: SignatureStatus) -> &'static str`

- [ ] **Step 1: Add verbatim v0.1.2 fixture `crates/core/tests/fixtures/settings_v012.json`**

Exact 8 camelCase keys matching `crates/app/src/dto.rs::SettingsDto` (`theme: "dark"`, `density: "compact"`, `reduceMotion: false`, `refreshIntervalMs: 1000`, `startPaused: false`, `ancestorDepth: 5`, `showExitedChildren: true`, `hideSensitiveValues: false`).

- [ ] **Step 2: Write failing tests in `crates/core/tests/parity_core_tests.rs`**

Assert:
- `settings_v012_fixture_round_trip`: deserializes `settings_v012.json` to `AppSettings::default()` and re-serializes with exact camelCase keys.
- `settings_custom_interval_and_unknown_keys`: JSON with `"refreshIntervalMs": 10000`, `"futureFlag": true`, and omitted `"showExitedChildren"` deserializes cleanly, validates `Ok(())`, and defaults `show_exited_children == true`.
- `settings_validation_rejects_out_of_bounds`: rejects `refresh_interval_ms` of `Some(100)` and `Some(999_999)`, and `ancestor_depth` of `1` and `50`; accepts `None`, `Some(500)`, `Some(60_000)`, depth `3..=10`.
- `mask_sensitive_matches_v012`: `User` → `"[hidden user]"`, `Path` (`"C:\\Users\\Alice\\app.exe"` and `"/a/b/c"`) → `"…\\app.exe"` / `"…\\c"`, `Command` → `"[hidden — Hide sensitive values is on]"`, empty stays empty, `hide = false` returns verbatim.
- `format_helpers_match_ui_types_ts`: `format_bytes(None)` `"—"`, `512` `"512 B"`, `2048` `"2 KB"`, `50 MB` `"50.0 MB"`, `200 MB` `"200 MB"`, `2 GB` `"2.00 GB"`; `format_cpu(Some(0.04))` `"0.0%"`, `Some(12.34)` `"12.3%"`, `Some(140.0)` `"100%"`, `Some(-1.0)` `"—"`; `format_base_address(0x1400)` `"0x000000001400"`; `unavailable_text(&UnavailableReason::AccessDenied)` `"Not visible — access denied"`; `inference_label(InferenceReason::TimestampsUnavailable)` `"start times unavailable"`; `state_label(RelationState::Unavailable, None)` `"Not visible"`.

- [ ] **Step 3: Run tests to verify failure**

Run: `cargo test -p processlens-core --test parity_core_tests`
Expected: FAIL with missing modules `settings` and `format`.

- [ ] **Step 4: Implement `crates/core/src/settings.rs`, `crates/core/src/format.rs`, and re-export from `crates/core/src/lib.rs`**

Follow exact formatting branches from `ui/src/lib/types.ts:311-454` (keeping `crates/core/src/availability.rs` untouched so existing core evidence strings and tests stay identical). Ensure `AppSettings` uses `#[serde(default, rename_all = "camelCase")]`.

- [ ] **Step 5: Verify core tests, clippy, and formatting**

Run: `cargo test -p processlens-core --test parity_core_tests; cargo clippy -p processlens-core --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 6: Commit**

```bash
git add crates/core/src/settings.rs crates/core/src/format.rs crates/core/src/lib.rs crates/core/tests/fixtures/settings_v012.json crates/core/tests/parity_core_tests.rs
git commit -m "feat(core): add pure settings, masking, and formatting helpers"
```

---

### Task 2: Pure Deterministic Graph Layout & Relationship Highlighting

**Files:**
- Create: `crates/core/src/layout.rs`
- Create: `crates/core/src/highlight.rs`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/parity_core_tests.rs`

**Interfaces:**
- Consumes: `crate::availability::RelationState`, `crate::roadmap::{HubKind, HubState, RoadmapModel}`
- Produces:
  - `layout.rs`: `pub enum GraphLayoutMode { Standard, Crescent }`, `LayoutNodeKind { Focus, Ancestor, Ghost, Child, Overflow, Hub, HubItem }`, `LayoutRegion { Origin, Focus, Children, Modules, Network, Services }`, `LayoutNode`, `LayoutEdge`, `LayoutColumns`, `LayoutBounds`, `LayoutResult`, `LayoutFilters`, `LayoutOptions`, `pub mod layout_constants` (exact constants matching `ui/src/lib/roadmap/layout.ts:57-97`), `pub fn layout_roadmap(model: &RoadmapModel, options: &LayoutOptions) -> LayoutResult`.
  - `highlight.rs`: `pub struct RelationshipGraph`, `pub struct RelationshipHighlight { pub anchor_id: String, pub ancestor_ids: BTreeSet<String>, pub descendant_ids: BTreeSet<String>, pub node_ids: BTreeSet<String>, pub edge_ids: BTreeSet<String> }`, `pub fn build_relationship_graph(nodes: &[LayoutNode], edges: &[LayoutEdge]) -> RelationshipGraph`, `pub fn resolve_highlight_anchor<'a>(selected_id: Option<&'a str>, hovered_id: Option<&'a str>, visible_ids: &BTreeSet<String>) -> Option<&'a str>`, `pub fn compute_relationship_highlight(graph: &RelationshipGraph, anchor_id: Option<&str>) -> Option<RelationshipHighlight>`.

- [ ] **Step 1: Port all test cases from `ui/src/lib/roadmap/layout.test.ts` and `highlight.test.ts` into `crates/core/tests/parity_core_tests.rs`**

Cover: 3-column coordinate stability when appending child N (existing slots `0..N-1` never shift), `MAX_VISIBLE_CHILDREN = 8` overflow node + `edge:` prefix, `Standard` 2-column hub grid vs `Crescent` symmetric right-bulging arc, multi-hub vertical clearance, `nav_order` left-to-right ordering, filter toggling, empty/missing-endpoint graph safety, cycle-safe highlight traversal, and hover-over-selection anchor precedence.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-core --test parity_core_tests layout highlight`
Expected: FAIL with missing modules `layout` and `highlight`.

- [ ] **Step 3: Implement `crates/core/src/layout.rs` and `crates/core/src/highlight.rs` and re-export from `crates/core/src/lib.rs`**

Preserve exact numeric constants from `ui/src/lib/roadmap/layout.ts:57-97` (`FOCUS_W = 264.0`, `FOCUS_H = 104.0`, `ANCESTOR_START_X = -310.0`, `ANCESTOR_STEP_X = 256.0`, `DEPS_X = 328.0`, `CHILD_START_Y = -240.0`, `CHILD_STEP_Y = 80.0`, `CRESCENT_BASE_X = 252.0`, `CRESCENT_DEPTH_X = 132.0`, `CRESCENT_ITEM_STEP_Y = 48.0`, etc.) and `edge:` synthesized hub/item/overflow edge IDs.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p processlens-core --test parity_core_tests; cargo clippy -p processlens-core --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/core/src/layout.rs crates/core/src/highlight.rs crates/core/src/lib.rs crates/core/tests/parity_core_tests.rs
git commit -m "feat(core): port deterministic graph layout and relationship highlighting"
```

---

### Task 3: Pure Explorer Projection, Quick Filters, Tree Mode & Diff Helpers

**Files:**
- Create: `crates/core/src/explorer.rs`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/parity_core_tests.rs`

**Interfaces:**
- Consumes: `crate::availability::{Field, TIMESTAMP_TOLERANCE_MS}`, `crate::identity::{AccessStatus, ProcessKey, ProcessRecord, SnapshotDiff}`, `crate::tree::build_pid_index`
- Produces:
  - `pub const ORPHAN_GROUP_ID: &str = "__group:orphans__";`
  - `pub enum SortColumn { Name, Pid, Ppid, Cpu, Memory, StartTime }`
  - `pub enum SortDirection { Asc, Desc }`
  - `pub enum QuickFilter { All, ActiveCpu, Inspectable, Protected }`
  - `pub struct DiffApplyResult { pub topology_changed: bool, pub metrics_changed: bool, pub removed_ids: Vec<String>, pub added_ids: Vec<String> }`
  - `pub enum TableDisplayRow { Process { id: String, depth: usize, has_children: bool, expanded: bool, record: ProcessRecord }, Group { id: String, label: String, count: usize, expanded: bool } }`
  - `pub struct ExplorerCounts { pub total_count: usize, pub restricted_count: usize }`
  - `pub fn default_sort_direction(col: SortColumn) -> SortDirection`
  - `pub fn apply_diff_to_map(map: &mut BTreeMap<String, ProcessRecord>, diff: &SnapshotDiff) -> DiffApplyResult`
  - `pub fn project_explorer_rows(by_id: &BTreeMap<String, ProcessRecord>, search_query: &str, quick_filter: QuickFilter, tree_mode: bool, sort_column: SortColumn, sort_direction: SortDirection, collapsed_groups: &BTreeSet<String>) -> (Vec<TableDisplayRow>, ExplorerCounts)`
  - `pub fn pick_initial_selection(rows: &[TableDisplayRow]) -> Option<ProcessKey>` (first `Accessible` with `pid > 4`, falling back to first process row)

- [ ] **Step 1: Write failing tests in `crates/core/tests/parity_core_tests.rs`**

Port all 4 cases from `ui/src/lib/stores/processes.test.ts` plus:
- `explorer_tree_pid_reuse_routes_to_orphans`: child started at `1000`, newer process reusing child's `ppid` started at `5000` (`> 1000 + 1000`) → child routed into `ORPHAN_GROUP_ID`, never attached beneath the newer process.
- `explorer_tree_search_promotes_child_when_parent_filtered`: valid parent exists in `by_id` but does not match search → matching child appears at `depth = 0` under `roots` (not `orphans`).
- `explorer_quick_filter_flattens_depth_to_zero`: with `tree_mode = true` and `QuickFilter::ActiveCpu` (`>= 0.1%`), every returned row has `depth == 0` and no group rows appear (fixing v0.1.2's stale indentation quirk).
- `explorer_restricted_count_is_post_search`: `total_count` equals full `by_id.len()`, `restricted_count` equals post-search `access != Accessible` count.
- `explorer_sort_unavailable_positions_and_ascii_tie_break`: unavailable `cpu`/`memory` sort as `-1.0`/`-1` (first in asc), missing `creation_time_ms` sorts as `i64::MAX` (last in asc), `name` uses ASCII case-insensitive comparison with PID tie-break.
- `explorer_pick_initial_selection_skips_system_and_denied`: skips PID 0/4 and `AccessDenied` when an accessible `pid > 4` exists.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-core --test parity_core_tests explorer`
Expected: FAIL with missing module `explorer`.

- [ ] **Step 3: Implement `crates/core/src/explorer.rs` and re-export from `crates/core/src/lib.rs`**

Use `crate::tree::build_pid_index` (first-record-wins consistently), guard tree traversal with a `visited` set and depth clamp `10`, and sort sibling/root lists cleanly inside each group.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p processlens-core --test parity_core_tests; cargo clippy -p processlens-core --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/core/src/explorer.rs crates/core/src/lib.rs crates/core/tests/parity_core_tests.rs
git commit -m "feat(core): add pure Explorer projection, quick filters, and tree helpers"
```

---

### Task 4: Pure Roadmap Runtime Cache, Live-Tick Reconciliation, Why-Synthesis, Search & Glossary

**Files:**
- Create: `crates/core/src/roadmap_runtime.rs`
- Create: `crates/core/src/glossary.rs`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/parity_core_tests.rs`

**Interfaces:**
- Consumes: `crate::availability::{Evidence, InferenceReason, RelationState, TimestampMs}`, `crate::identity::{ProcessKey, ProcessRecord, SnapshotDiff}`, `crate::inspector::SystemInspector`, `crate::roadmap::{HubKind, RoadmapEdge, RoadmapError, RoadmapInputs, RoadmapMode, RoadmapModel, RoadmapNode, RoadmapOptions, build_roadmap}`, `crate::layout::LayoutRegion`, `crate::format::state_label`
- Produces:
  - `roadmap_runtime.rs`: `pub const ROADMAP_LRU_CAP: usize = 10;`, `pub struct RoadmapCache`, `pub struct WhyTarget { pub title: String, pub subtitle: Option<String>, pub state: RelationState, pub inference: Option<InferenceReason>, pub evidence: Evidence, pub exited_at_ms: Option<TimestampMs> }`, `pub struct NodeSearchMatch { pub id: String, pub label: String, pub subtitle: String, pub region: LayoutRegion, pub collapsed_hub_id: Option<String>, pub inspect_tab: Option<HubKind> }`, `pub struct TickRoadmapOutcome { pub changed: bool, pub focus_exited_at_ms: Option<TimestampMs> }`, `impl RoadmapCache { pub fn new(capacity: usize) -> Self; pub fn build_or_get<I: SystemInspector + ?Sized>(...) -> Result<RoadmapModel, RoadmapError>; pub fn invalidate(&mut self); }`, `pub fn apply_tick_to_roadmap<F: Fn(TimestampMs) -> String>(model: &mut RoadmapModel, diff: &SnapshotDiff, sampled_at_ms: TimestampMs, show_exited_children: bool, format_time: F) -> TickRoadmapOutcome`, `pub fn get_node_by_id(model: &RoadmapModel, id: &str, format_time: &dyn Fn(TimestampMs) -> String) -> Option<RoadmapNode>`, `pub fn get_edge_by_id(model: &RoadmapModel, id: &str) -> Option<RoadmapEdge>`, `pub fn search_roadmap_nodes(model: &RoadmapModel, query: &str, expanded_hubs: &BTreeSet<String>) -> Vec<NodeSearchMatch>`.
  - `glossary.rs`: `pub struct GlossaryEntry { pub term: &'static str, pub definition: &'static str }`, `pub const GLOSSARY_ENTRIES: &[GlossaryEntry]` (all 20 entries verbatim from `ui/src/lib/glossary.ts`), `pub fn filter_glossary(query: &str) -> Vec<&'static GlossaryEntry>`.

- [ ] **Step 1: Write failing tests in `crates/core/tests/parity_core_tests.rs`**

Assert:
- `roadmap_cache_lru_and_historical_fallback`: evicts oldest beyond cap; cached exited focus returns `RoadmapMode::Historical`.
- `apply_tick_focus_exit_and_ancestor_ghost`: focus removal sets `RoadmapMode::Historical` and returns `focus_exited_at_ms`; ancestor removal converts node to `NodeKind::MissingParent`, sets `key = None`, updates label, flips edge to `RelationState::Inferred` + `InferenceReason::ParentExited`.
- `apply_tick_show_exited_children_true_vs_false`: when `true`, exited child stays dimmed with `exited_at_ms`; when `false`, exited child + its `child_edges` are omitted, `total_children_count` & `summary_sentence` update, and surviving children keep their existing slots (no overflow promotion).
- `apply_tick_pid_reuse_does_not_merge_identity`: removing `555:1000` and adding `555:9000` marks `555:1000` exited without overwriting it with `555:9000`.
- `apply_tick_focus_subtitle_preserves_access_suffix`: preserves `(access denied)` / `(identity unverified)` suffixes when updating CPU.
- `roadmap_why_synthesis_and_search_extended_fields`: `get_edge_by_id` resolves both `e:` model edges and `edge:` hub/item/overflow edges; `search_roadmap_nodes` matches `remote_port`, `company_name`, and service `state`, caps at 40, sets `collapsed_hub_id` when collapsed, and sets `inspect_tab` even for items beyond `MAX_HUB_PREVIEW_ITEMS` (12).
- `glossary_contains_20_entries_and_filters`: `GLOSSARY_ENTRIES.len() == 20`, case-insensitive filtering works.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-core --test parity_core_tests roadmap glossary`
Expected: FAIL with missing modules.

- [ ] **Step 3: Implement `crates/core/src/roadmap_runtime.rs`, `crates/core/src/glossary.rs`, and re-export from `crates/core/src/lib.rs`**

Keep `crates/core` completely timezone- and OS-independent by using the `format_time` callback specified in `Interfaces`.

- [ ] **Step 4: Run full `processlens-core` suite + clippy + fmt**

Run: `cargo fmt --check; cargo clippy -p processlens-core --all-targets -- -D warnings; cargo test -p processlens-core`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/core/src/roadmap_runtime.rs crates/core/src/glossary.rs crates/core/src/lib.rs crates/core/tests/parity_core_tests.rs
git commit -m "feat(core): add roadmap runtime cache, tick reconciliation, search, and glossary"
```

---

## Stage 2 — Native Crate Foundation, Vertical Slice & MANDATORY AccessKit Gate (`crates/native`)

### Task 5: `crates/native` Scaffolding, DX12 + Explicit WARP Policy, OS Helpers, Atomic Persistence & `DemoMockInspector`

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/native/Cargo.toml`
- Create: `crates/native/src/main.rs` (minimal stub launching with `wgpu` DX12 + WARP policy)
- Create: `crates/native/src/os.rs`
- Create: `crates/native/src/persistence.rs`
- Create: `crates/native/src/demo_mock.rs`

**Interfaces:**
- Consumes: `processlens_core::{AppSettings, MockInspector, SystemInspector, TimestampMs, ...}`, `processlens_windows::WindowsInspector` (Windows cfg only)
- Produces:
  - `os.rs`: `pub fn resolve_settings_path() -> PathBuf`, `pub fn detect_system_dark_mode() -> bool`, `pub fn detect_os_reduced_motion() -> bool`, `pub fn format_time_local(ms: Option<TimestampMs>) -> String`, `pub fn format_start_time_local(ms: Option<TimestampMs>) -> String`, `pub fn format_date_time_local(ms: Option<TimestampMs>) -> String`, `pub trait ClipboardWriter { fn write_text(&mut self, text: &str) -> Result<(), String>; }`, `pub struct SystemClipboard`, `pub fn copy_with_feedback(writer: &mut dyn ClipboardWriter, label: &str, value: &str) -> (bool, String)`.
  - `persistence.rs`: `pub const SETTINGS_FILE_NAME: &str = "settings.json";`, `pub fn load_from_path(path: &Path) -> AppSettings`, `pub fn save_to_path(path: &Path, settings: &AppSettings) -> Result<AppSettings, String>`, `pub fn reset_at_path(path: &Path) -> Result<AppSettings, String>`.
  - `demo_mock.rs`: `pub struct DemoMockInspector` implementing `SystemInspector` (reproducing `ui/src/lib/mockData.ts` scenarios: CPU/mem jitter, exits, `Code.exe` overflow, PID reuse, `svchost.exe` 4 services, `MsMpEng.exe` protected, signature states).
  - `main.rs`: `pub enum AdapterAttempt { HardwareFailed, WarpFallback }` + `pub fn build_native_options(use_warp: bool) -> eframe::NativeOptions` (`viewport` `1360×880`, min `1024×640`, title `"ProcessLens"`, embedded icon).

- [ ] **Step 1: Add `"crates/native"` to root `Cargo.toml` and create `crates/native/Cargo.toml`**

Pin `MIT OR Apache-2.0` versions of `eframe` (`default-features = false`, `features = ["wgpu", "accesskit", "x11", "wayland"]` on non-Windows or Windows-scoped `wgpu` DX12-only — keep `dx12` only on Windows targets without Vulkan/GL bloat), `egui`, `egui_extras`, `arboard`, `image` (`default-features = false, features = ["png"]`), `serde_json`, `processlens-core`, and target-gated `[target.'cfg(windows)'.dependencies]` for `processlens-windows` and `windows = "0.101"` (`Win32_Foundation`, `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`, `Win32_System_Registry`, `Win32_System_Time`, `Win32_Storage_FileSystem`).

- [ ] **Step 2: Write unit tests in `persistence.rs`, `os.rs`, `demo_mock.rs`, and `main.rs`**

Assert:
- `persistence_migration_matrix`: verbatim `crates/core/tests/fixtures/settings_v012.json` load, partial JSON default fill, unknown extra keys ignored, out-of-range fallback without modifying disk file, corrupt JSON fallback without clobbering disk, unique-temp atomic save + overwrite, reset deletes file.
- `clipboard_error_propagates_to_announcement`: failing mock `ClipboardWriter` returns `(false, "Could not copy Image path.")`; succeeding returns `(true, "Image path copied.")`.
- `wgpu_adapter_fallback_policy`: explicit helper switches from hardware DX12 attempt to `force_fallback_adapter = true` (WARP) when hardware device/surface initialization returns `Err`, rather than assuming automatic fallback.
- `demo_mock_produces_rich_scenarios_and_jitter`: consecutive `sample_processes()` calls yield CPU delta variation, include protected/PID-reuse/overflow/4-service `svchost` scenarios, and stay headless (zero GPU required).

- [ ] **Step 3: Run tests to verify failure**

Run: `cargo test -p processlens-native`
Expected: FAIL (missing implementations).

- [ ] **Step 4: Implement `os.rs`, `persistence.rs`, `demo_mock.rs`, and minimal `main.rs`**

In `persistence.rs`, write to a unique temp file (`settings.<pid>.<counter>.tmp`) and replace via `ReplaceFileW` / `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` on Windows (fallback `fs::rename` on non-Windows). Keep `os.rs` `windows` `0.101` types strictly internal to `os.rs` / `persistence.rs` so they never collide with older transitive `windows` crate versions inside `eframe`/`wgpu`.

- [ ] **Step 5: Run clippy and unit tests (confirm `crates/app` and `ui/` remain untouched)**

Run: `cargo test -p processlens-native; cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS, 0 warnings, zero hardware GPU needed in tests.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock crates/native/Cargo.toml crates/native/src/main.rs crates/native/src/os.rs crates/native/src/persistence.rs crates/native/src/demo_mock.rs
git commit -m "feat(native): scaffold crate, DX12+WARP policy, OS helpers, atomic settings, and demo mock"
```

---

### Task 6: Reactive Backend Coordinator (`backend.rs`)

**Files:**
- Create: `crates/native/src/backend.rs`
- Modify: `crates/native/src/main.rs`

**Interfaces:**
- Consumes: `processlens_core::{Capabilities, ProcessKey, ProcessRecord, QuickDetail, RoadmapCache, RoadmapMode, RoadmapModel, RoadmapOptions, SignatureInfo, SnapshotDiff, SystemInspector, TimestampMs, diff_rows, Field}`
- Produces:
  - `pub struct Diagnostics { pub repaint_count: AtomicU64, pub tick_count: AtomicU64, pub poll_count: AtomicU64, pub last_sample_duration_us: AtomicU64, pub worker_skipped_jobs: AtomicU64 }`
  - `pub enum WorkerResponse { Detail { gen: u64, key: ProcessKey, result: Result<QuickDetail, String> }, Roadmap { gen: u64, key: ProcessKey, result: Result<RoadmapModel, String> }, Signature { gen: u64, key: ProcessKey, result: Result<Field<SignatureInfo>, String> } }`
  - `pub struct SnapshotUpdate { pub seq: u64, pub sampled_at_ms: TimestampMs, pub monitoring_started_at_ms: TimestampMs, pub rows: Arc<Vec<ProcessRecord>>, pub diff: SnapshotDiff, pub last_error: Option<String> }`
  - `pub struct NativeBackend` with:
    - `pub fn new(inspector: Arc<dyn SystemInspector>, initial_interval_ms: Option<u32>, start_paused: bool, wake: Arc<dyn Fn() + Send + Sync>) -> Self`
    - `pub fn capabilities(&self) -> &Capabilities`
    - `pub fn diagnostics(&self) -> &Arc<Diagnostics>`
    - `pub fn take_pending_snapshot(&self) -> Option<SnapshotUpdate>` (coalesced latest update)
    - `pub fn drain_worker_responses(&self) -> Vec<WorkerResponse>`
    - `pub fn set_monitoring(&self, interval_ms: Option<u32>, paused: bool)`
    - `pub fn trigger_manual_sample(&self)`
    - `pub fn request_detail(&self, key: ProcessKey) -> u64`
    - `pub fn request_roadmap(&self, key: ProcessKey, options: RoadmapOptions, mode: RoadmapMode, refresh: bool, sampled_at_ms: TimestampMs, monitoring_started_at_ms: TimestampMs) -> u64`
    - `pub fn request_signature(&self, key: ProcessKey) -> u64`
    - `pub fn shutdown(&self, worker_timeout: Duration)`

- [ ] **Step 1: Write failing unit tests in `crates/native/src/backend.rs`**

Assert:
- `sampler_paused_performs_zero_polls`: initialized with `start_paused = true`, wait 150 ms → `poll_count == 1` (startup baseline only), zero subsequent polls, wake callback not fired after startup.
- `sampler_resumes_and_coalesces_ticks`: changing `set_monitoring(Some(50), false)` wakes sampler; multiple ticks before `take_pending_snapshot()` coalesce cleanly without panicking or losing latest `seq`.
- `worker_skips_superseded_jobs_before_execution_and_exits_bounded`: queue 20 `request_detail` calls while a test inspector blocks the first call for 80 ms → worker executes the first and skips superseded intermediate jobs by checking the `AtomicU64` latest-gen token *before starting* (`worker_skipped_jobs >= 15`), completes the 20th, and `shutdown(Duration::from_millis(50))` returns promptly even if a slow call (`WinVerifyTrust` simulation) is still blocked.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-native backend`
Expected: FAIL (module missing).

- [ ] **Step 3: Implement `crates/native/src/backend.rs`**

Keep `wake: Arc<dyn Fn() + Send + Sync>` injectable so unit tests run completely headless without an `egui::Context`; in `main.rs`/`app.rs`, wrap `egui_ctx.request_repaint()`. Maintain canonical single-direction locking and never hold the shared state lock across `inspector.sample_processes()` (swap `shared` only after sampling returns). On `shutdown`, signal `stop = true` on sampler `Condvar` + join sampler, drop worker sender, and wait on a channel/flag with `worker_timeout` before detaching if blocked.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p processlens-native backend; cargo clippy -p processlens-native --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/native/src/backend.rs crates/native/src/main.rs
git commit -m "feat(native): add reactive sampler, pre-exec cancellable worker, and diagnostics"
```

---

### Task 7: React Flow Token Theme, Static Windows Fonts, Logo & 38 Vector Icons

**Files:**
- Create: `crates/native/src/theme.rs`
- Create: `crates/native/src/icons.rs`

**Interfaces:**
- Consumes: `processlens_core::{DensitySetting, ThemeSetting}`
- Produces:
  - `theme.rs`: `pub struct ThemeTokens` (exact hex colors ported 1:1 from `ui/src/styles/tokens.css` for Dark and Light, radii, spacing, density row heights `28.0` / `36.0`, `topbar_h = 46.0`, `statusbar_h = 28.0`), `pub fn tokens_for(dark: bool) -> ThemeTokens`, `pub fn apply_theme(ctx: &egui::Context, tokens: &ThemeTokens, density: DensitySetting)`, `pub fn load_windows_fonts(ctx: &egui::Context)`, `pub fn ensure_unicode_fallback(ctx: &egui::Context, text: &str)` (lazy load only if non-ASCII glyphs appear), `pub fn load_brand_icon_rgba() -> (Vec<u8>, u32, u32)` (decoding `crates/app/icons/128x128.png` via `include_bytes!`), reusable primitives: `pill_badge`, `state_chip`, `section_heading`, `toolbar_chip`.
  - `icons.rs`: `pub enum IconName` (all 38 icon names from `ui/src/components/Icon.svelte`), `pub fn draw_icon(painter: &egui::Painter, rect: egui::Rect, icon: IconName, color: egui::Color32)`.

- [ ] **Step 1: Write failing unit tests in `theme.rs` and `icons.rs`**

Assert:
- `tokens_match_css_hex_values`: verify dark/light `paper`, `paper_2`, `paper_3`, `paper_elevated`, `rule`, `ink`, `ink_2`, `ink_3`, `signal`, `danger` exact RGB values against `ui/src/styles/tokens.css`.
- `brand_icon_decodes_128x128`: `load_brand_icon_rgba()` returns `(len == 128*128*4, 128, 128)`.
- `font_loader_handles_missing_optional_files`: pure path resolver returns ordered static candidates (`segoeui.ttf`, `segoeuib.ttf`, `seguisb.ttf`; `CascadiaMono.ttf` → `consola.ttf`) without failing if files are absent.
- `all_38_icons_have_distinct_name_mapping`: exhaustive match compiles cleanly over all `IconName` variants.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-native theme icons`
Expected: FAIL.

- [ ] **Step 3: Implement `crates/native/src/theme.rs` and `crates/native/src/icons.rs`**

Never load `SegUIVar.ttf` (use static `segoeui.ttf` / `segoeuib.ttf` for reliable bold weights in `egui`/`ab_glyph`). Disable `egui`'s default `zoom_with_keyboard` inside `apply_theme` (`ctx.options_mut(|o| o.zoom_with_keyboard = false)`).

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p processlens-native theme icons; cargo clippy -p processlens-native --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/native/src/theme.rs crates/native/src/icons.rs
git commit -m "feat(native): add React Flow theme tokens, static font chain, and vector icons"
```

---

### Task 8: Vertical Slice + MANDATORY AccessKit / Narrator Stop-and-Reassess Gate

**Files:**
- Create: `crates/native/src/a11y.rs`
- Create: `crates/native/src/app.rs` (vertical slice wired to Explorer table, TopBar, StatusBar, announcer)
- Create: `crates/native/src/views/mod.rs`
- Create: `crates/native/src/views/top_bar.rs`
- Create: `crates/native/src/views/status_bar.rs`
- Create: `crates/native/src/views/explorer.rs`
- Modify: `crates/native/src/main.rs`

**Interfaces:**
- Consumes: `backend.rs`, `theme.rs`, `icons.rs`, `os.rs`, `persistence.rs`, `processlens_core::{explorer::*, format::*, settings::*}`
- Produces:
  - `a11y.rs`: `pub struct Announcer` (`pub fn announce(&mut self, msg: impl Into<String>)`, `pub fn render_live_region(&self, ui: &mut egui::Ui)` emitting an AccessKit `Live::Polite` node that triggers even on repeated identical messages via sequence counter/nonce), `pub fn annotate_table_header(response: &egui::Response, label: &str, sort: Option<SortDirection>)`, `pub fn annotate_table_row(response: &egui::Response, row_index: usize, row_count: usize, selected: bool, summary: &str)`.
  - `views/top_bar.rs`, `views/status_bar.rs`, `views/explorer.rs` (toolbar, search, 4 quick filter chips with counts, Tree mode checkbox, refresh interval dropdown showing custom value if outside `{500, 1000, 2000, 5000}`, Pause/Resume, manual refresh, virtualized `egui_extras::TableBuilder` with 6 sortable columns, inline CPU bars `> 0.05%` / high `>= 20%`, lock icon, masked row tooltips when `hide_sensitive_values` is on, tree guides & orphan group, keyboard `ArrowUp`/`ArrowDown`/`Enter`/`Space`).
  - `app.rs`: `pub struct ProcessLensApp` implementing `eframe::App` with strict reactive repaint (zero unconditional `request_repaint()`), `--mock` / `--diagnostics` / `--bench-exit-after` support.

- [ ] **Step 1: Write failing headless AccessKit & vertical-slice tests in `crates/native/src/a11y.rs` and `app.rs`**

Assert:
- `announcer_emits_polite_live_node_and_reannounces_same_message`: triggering `"Monitoring paused."` twice produces distinct AccessKit updates with `Live::Polite`.
- `table_accessibility_annotations_set_role_sort_and_selection`: using `egui::Context::run` with `enable_accesskit`, verify header nodes carry column header role + sort direction and row nodes carry selected state, row index, and full readable summary (`name`, `PID`, `PPID`, `CPU`, `Memory`, `Start time`).
- `explorer_custom_interval_renders_in_dropdown_state`: when `settings.refresh_interval_ms == Some(10_000)`, dropdown displays `"Refresh 10 s"` instead of blank.
- `app_paused_idle_requests_zero_repaints`: running 3 idle frames after startup with `start_paused = true` produces zero extra `repaint_count` driven by the app.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-native a11y app`
Expected: FAIL.

- [ ] **Step 3: Implement `a11y.rs`, `top_bar.rs`, `status_bar.rs`, `explorer.rs`, `app.rs`, and wire `main.rs`**

Keep `TopBar`, `StatusBar`, and `Explorer` table matched tightly to `tokens.css` (mono/tabular numeric alignment, right-aligned PID/PPID/CPU/Memory/Start time, `compact` 28 px / `comfortable` 36 px). Mask `image_path` in row hover tooltips whenever `hide_sensitive_values == true`.

- [ ] **Step 4: Run automated tests & release build**

Run: `cargo test -p processlens-native; cargo clippy -p processlens-native --all-targets -- -D warnings; cargo build -p processlens-native --release`
Expected: PASS, 0 warnings, standalone `target/release/processlens-native.exe` built.

- [ ] **Step 5: MANDATORY MANUAL GATE — Windows Narrator, Accessibility Insights & Early N150 Check**

Launch `target\release\processlens-native.exe` (and `--mock`) and verify:
1. **Windows Narrator + Accessibility Insights:**
   - TopBar tabs, `No network` pill, theme toggle, Glossary/Shortcuts/Settings buttons read with accurate roles/states.
   - Explorer table headers announce column name + sort direction; rows announce process summary + selected state; ArrowUp/ArrowDown moves focus cleanly; Pause/Resume announces politely.
2. **Early cold-start & memory check:** record initial cold-start time, process count (`1`), working set, and private bytes vs. the §11 targets (`≤ 70 MB` WS, `≤ 45 MB` private, `≤ 400 ms` cold start).
3. **STOP-AND-REASSESS GATE:** If custom AccessKit integration on `egui_extras::TableBuilder` proves unreliable with Windows Narrator (e.g., Narrator skips rows, drops sort state, or loses focus during ticks), **STOP and hand back to reassess** rather than silently reducing Explorer accessibility or proceeding to Task 9.

- [ ] **Step 6: Commit (only after Step 5 passes)**

```bash
git add crates/native/src/a11y.rs crates/native/src/app.rs crates/native/src/main.rs crates/native/src/views/
git commit -m "feat(native): add vertical slice with Explorer TableBuilder and AccessKit parity"
```

---

## Stage 3 — Full Feature, Interaction & UX Parity (`crates/native/src/views/*`)

### Task 9: Explorer Details Pane, Keyboard-Resizable Split & Pinned Exited State

**Files:**
- Create: `crates/native/src/views/explorer_details.rs`
- Modify: `crates/native/src/views/explorer.rs`
- Modify: `crates/native/src/app.rs`

**Interfaces:**
- Consumes: `SelectionState` (`selected_id`, `selected_key`, `pinned_record`, `exited_at_ms`, `detail`, `detail_loading`, `detail_error`, per-`ProcessKey` `signatures: HashMap<ProcessKey, SignatureState>`), `os::copy_with_feedback`, `processlens_core::{format::*, settings::mask_sensitive}`
- Produces:
  - `explorer_details.rs`: `pub fn render_explorer_details(...)` (metric cards: `CPU`, `Private WS` showing `—` with NO working-set fallback, `Commit`; pinned exited banner; `Open Process Graph` button; Identity & Origin with clickable parent link matching exact `ProcessKey` only — never bare `pid`; Command line + `Copy` hidden when masked; offline `Verify` + retry on error; unverified File Metadata; loading/error/empty states).
  - Resizable vertical splitter (`300.0..=480.0` px, default `364.0` px) with `ArrowLeft`/`ArrowRight` keyboard adjustment (`±16 px`).

- [ ] **Step 1: Write failing tests for pinned exit, exact `ProcessKey` parent jump, and `Private WS` non-fallback**

Assert:
- `selected_process_exit_pins_last_record_and_announces`: removing selected `555:1000` freezes `pinned_record`, sets `exited_at_ms`, and queues polite announcement; selecting another row clears it.
- `parent_jump_ignores_bare_pid_on_reuse`: if parent key `100:500` is missing while `100:9000` exists, `select_parent(100:500)` does **not** jump to `100:9000` (fixes v0.1.2 bug).
- `details_private_ws_never_falls_back_to_working_set`: unavailable `private_working_set_bytes` with available `working_set_bytes` renders `"—"` in the Details card.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-native explorer_details`
Expected: FAIL.

- [ ] **Step 3: Implement `views/explorer_details.rs`, wire splitter into `views/explorer.rs`, and hook `request_detail` / `request_signature` in `app.rs`**

Store `SignatureState` keyed strictly by `ProcessKey`. Keep `Copy` buttons hidden when `hide_sensitive_values == true` and trigger `os::copy_with_feedback` + `1.6 s` `"Copied"` state on click.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p processlens-native; cargo clippy -p processlens-native --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/native/src/views/explorer_details.rs crates/native/src/views/explorer.rs crates/native/src/app.rs
git commit -m "feat(native): add Explorer Details pane, resizable split, and pinned exit state"
```

---

### Task 10: Process Graph Header, Search Popover, Outline View & 5-Tab Virtualized Inspector

**Files:**
- Create: `crates/native/src/views/process_graph.rs`
- Create: `crates/native/src/views/graph_outline.rs`
- Create: `crates/native/src/views/graph_inspector.rs`
- Modify: `crates/native/src/views/mod.rs`
- Modify: `crates/native/src/app.rs`

**Interfaces:**
- Consumes: `processlens_core::{roadmap_runtime::*, layout::LayoutFilters, format::*}`
- Produces:
  - `process_graph.rs`: 2-bar header (Back/Explorer, breadcrumb trail, Live/Paused/Historical pill, `Find node or item…` search popover with `Reveal` badges covering up to 40 matches including items beyond 12, `Standard | Crescent` toggle, `Canvas | Outline` toggle, Refresh, Inspector toggle), context strip (summary sentence + 4 filter chips with counts), historical exit banner, narrow-window `< 1200 px` depth cap (`min(3, settings.ancestor_depth)`).
  - `graph_outline.rs`: Accessible card-based Outline view mirroring `ProcessGraphOutline.svelte` (Focus, Origin + `Show more ancestors`, Children + `Reveal all`, Modules/Network/Services hubs + `Inspect list` + `Why?`, filter-restore buttons, Observation Limits).
  - `graph_inspector.rs`: Resizable Inspector (`300.0..=520.0` px, default `380.0` px, keyboard splitter) with 5 tabs (`Details`, `Children`, `Modules`, `Network`, `Services`), per-tab filter reset on tab switch, virtualized `44 px` rows (`egui_extras::ScrollArea::show_rows`), `svchost` shared-services callout, distinct `Not visible` vs `None observed`, Launch Facts (`user`, `elevation`, `image_path`, `signature`, `command_line` when available) + copy + per-`ProcessKey` `Verify sig` with retry on error.

- [ ] **Step 1: Write failing tests for breadcrumb signature scoping, search reveal, narrow-window depth cap, and tab reconciliation**

Assert:
- `inspector_signature_is_scoped_per_process_key`: switching back via `go_back()` / `jump_to_breadcrumb()` never displays the previous process's `SignatureInfo` (fixes v0.1.2 bug).
- `search_reveal_opens_tab_even_for_item_past_preview_cap`: clicking a search match for module index `20` expands the hub and switches Inspector to `Modules`.
- `narrow_window_caps_initial_ancestor_depth_to_three`: width `1100 px` with `ancestor_depth = 7` requests `3`; width `1360 px` requests `7`.
- `reentering_graph_tab_reconciles_missed_ticks`: exits occurring while on Explorer are reconciled immediately upon returning to the Graph tab.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-native process_graph`
Expected: FAIL.

- [ ] **Step 3: Implement `process_graph.rs`, `graph_outline.rs`, `graph_inspector.rs`, and wire into `app.rs`**

Wire `Canvas` placeholder slot temporarily to be replaced in Task 11; verify `Outline` view end-to-end with `1,200+` modules / `300+` endpoints / `250+` children from `--mock`.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p processlens-native; cargo clippy -p processlens-native --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/native/src/views/process_graph.rs crates/native/src/views/graph_outline.rs crates/native/src/views/graph_inspector.rs crates/native/src/views/mod.rs crates/native/src/app.rs
git commit -m "feat(native): add Process Graph header, Outline view, and virtualized Inspector"
```

---

### Task 11: Custom `Painter` Process Graph Canvas

**Files:**
- Create: `crates/native/src/views/graph_canvas.rs`
- Modify: `crates/native/src/views/process_graph.rs`

**Interfaces:**
- Consumes: `processlens_core::{layout::*, highlight::*, roadmap_runtime::*, format::*}`, `theme.rs`, `icons.rs`
- Produces:
  - Pure geometry helpers (unit-testable headless): `pub fn flatten_cubic_bezier(p0: Pos2, c1: Pos2, c2: Pos2, p3: Pos2, steps: usize) -> Vec<Pos2>`, `pub fn stroke_dashed_polyline(painter: &egui::Painter, pts: &[Pos2], dash: f32, gap: f32, phase: f32, stroke: egui::Stroke)`, `pub fn distance_to_polyline(p: Pos2, pts: &[Pos2]) -> f32`, `pub fn hit_test_edge(cursor_world: Pos2, zoom: f32, edges: &[(&LayoutEdge, Vec<Pos2>)], node_rects: &[egui::Rect]) -> Option<String>`, `pub fn compute_fit_view(bounds: LayoutBounds, viewport: Vec2) -> (f32, Vec2)` (`pad 44`, zoom `[0.35, 1.04]`), `pub fn cubic_ease_out(t: f32) -> f32`.
  - `pub struct GraphCanvasState` (pan, zoom `[0.35, 1.85]`, locked, show_minimap, hovered_node_id, hovered_edge_id, context_menu, fit animation state, hint_dismissed, press start pos for `<= 4 px` background click check).
  - `pub fn render_graph_canvas(...)`.

- [ ] **Step 1: Write failing geometry & canvas interaction unit tests in `crates/native/src/views/graph_canvas.rs`**

Assert:
- `bezier_hit_test_respects_zoom_and_node_occlusion`: hit tolerance scales cleanly with `1 / zoom`; points inside a node card rect never trigger edge hit.
- `fit_view_clamps_zoom_and_centers_bounds`: clamps within `[0.35, 1.04]`, `pad = 44`.
- `hub_click_and_context_menu_guard_empty_hubs`: empty/not-visible hub does **not** get added to `expanded_hubs` and does **not** show `"Expand items"` in its context menu.
- `hover_dash_animation_only_requests_repaint_when_hovered_and_motion_enabled`: zero `request_repaint_after` when `hovered_edge_id == None` or `reduce_motion == true`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-native graph_canvas`
Expected: FAIL.

- [ ] **Step 3: Implement `crates/native/src/views/graph_canvas.rs` and connect in `process_graph.rs`**

Include every parity detail from §7.3:
- Dual dot grid (`20 * zoom` minor clamped `>= 10 px`; `5×` major) tracking pan/zoom.
- World-space column labels (`Origin`, `Focus`, `Children & dependencies`).
- Solid (`reportedByWindows`), dashed `5 5` (`inferred`), dotted `1.5 4` (`unavailable`) flattened cubic Bézier edges + arrowheads + hover animated dash (`33 ms` repaint only while hovered & `!reduce_motion`) + clamped unscaled hover edge-label pill.
- All 7 card kinds (`focus` reading live CPU/memory with `private → working` fallback, `ancestor`, `child`, `ghost`, `overflow`, `hub`, `hubItem`).
- Hover-overrides-select relationship highlighting dimming unrelated cards/edges (never dimming search matches or owning hub of matched `hubItem`).
- Focus switch immediate fit; hub expand / layout switch `200 ms` cubic ease-out fit (instant if `reduce_motion`) **only** when bounds clip past `24 px` margin.
- Floating unscaled selected-card toolbar (`Focus`, `Expand`/`Collapse`, `Why` including `overflow` nodes; flips below when `< 42 px` from top; hidden while panning).
- `178×112` interactive minimap (click/drag pan, scroll zoom anchored to viewport center).
- Vertical viewport controls (`+`, `%` reset to 100%, `-`, Fit `0`, Center focus clamped `[0.85, 1.05]`, Lock, Toggle minimap).
- Right-click & `Shift+F10` / `ContextMenu` clamped menu; double-click process card to recenter, background to fit; dismissible hint banner; fixed legend bar.

- [ ] **Step 4: Run tests and clippy**

Run: `cargo test -p processlens-native; cargo clippy -p processlens-native --all-targets -- -D warnings`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/native/src/views/graph_canvas.rs crates/native/src/views/process_graph.rs
git commit -m "feat(native): add custom Painter Process Graph canvas with minimap, controls, and edge pills"
```

---

### Task 12: Overlays, Transactional `SettingsModal` & Global Keyboard / `Escape` Router

**Files:**
- Create: `crates/native/src/shortcuts.rs`
- Create: `crates/native/src/views/overlays.rs`
- Modify: `crates/native/src/app.rs`

**Interfaces:**
- Consumes: `processlens_core::{AppSettings, GLOSSARY_ENTRIES, filter_glossary, WhyTarget}`, `persistence.rs`, `backend.rs`, `a11y::Announcer`
- Produces:
  - `shortcuts.rs`: `pub struct ShortcutContext { pub active_view: ActiveView, pub context_menu_open: bool, pub why_open: bool, pub settings_open: bool, pub glossary_open: bool, pub shortcuts_open: bool, pub search_focused: bool, pub text_input_focused: bool, pub has_graph_highlight: bool, pub can_go_back: bool }`, `pub enum ShortcutAction { ... }`, `pub fn route_escape(ctx: &ShortcutContext) -> Option<ShortcutAction>`, `pub fn route_shortcut(...) -> Option<ShortcutAction>`.
  - `views/overlays.rs`: `pub struct SettingsTransaction { pub baseline: AppSettings, pub draft: AppSettings }`, `render_why_modal` (restoring focus to trigger `Id` on close), `render_settings_modal` (live visual preview + `Cancel` rollback + atomic `Save` applying live `refresh_interval_ms` / `ancestor_depth` / `show_exited_children` and next-launch `start_paused` + `Reset defaults`), `render_shortcuts_modal` (includes `Shift+F10`/`ContextMenu`), `render_glossary_drawer`.

- [ ] **Step 1: Write failing tests in `shortcuts.rs` and `overlays.rs`**

Assert:
- `escape_precedence_six_levels_including_search_blur`: verifies exact ordered dispatch: (1) close graph context menu → (2) close `Why?` modal (and restore focus ID) → (3) close Settings / Glossary / Shortcuts → (4) blur focused search input → (5) clear graph highlight (selection/hover) → (6) return from Process Graph to Explorer.
- `modal_open_suppresses_global_view_shortcuts`: with any modal/drawer open, `/`, `Ctrl+F`, `Ctrl+Enter`, `Alt+Left`, `?`, `W`, `R`, `+`/`-`/`0` return `None`.
- `settings_cancel_restores_visual_preview_and_save_applies_live`: changing `theme`/`density`/`reduce_motion`/`hide_sensitive_values` updates live preview immediately; `Cancel` (or `Esc`) restores `baseline` with zero disk write; changing `refresh_interval_ms`, `ancestor_depth`, `show_exited_children`, and `start_paused` then clicking `Save` persists atomically, immediately calls `set_monitoring` with new interval, updates open roadmap depth / exited-child visibility, and leaves paused state untouched for `start_paused`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p processlens-native shortcuts overlays`
Expected: FAIL.

- [ ] **Step 3: Implement `shortcuts.rs`, `views/overlays.rs`, and wire modal backdrop inertness + Tab trapping + pre-`TextEdit` `Escape` interception in `app.rs`**

Intercept `Escape` from raw `ctx.input_mut(|i| ...)` **before** widgets render so `TextEdit` cannot swallow it unpredictably.

- [ ] **Step 4: Run tests, clippy, and release build**

Run: `cargo test -p processlens-native; cargo clippy -p processlens-native --all-targets -- -D warnings; cargo build -p processlens-native --release`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/native/src/shortcuts.rs crates/native/src/views/overlays.rs crates/native/src/app.rs
git commit -m "feat(native): add overlays, transactional Settings Save/Cancel, and 6-level Escape router"
```

---

## Stage 4 — Side-by-Side Benchmarking & Pre-Cutover Parity Gate

### Task 13: Side-by-Side Benchmark Harness & Report

**Files:**
- Create: `scripts/bench-native-vs-tauri.ps1`
- Create: `docs/benchmarks/native-egui-vs-tauri.md`

**Interfaces:**
- Consumes: `target/release/processlens-native.exe` (`--diagnostics`, `--bench-exit-after`, `--mock`), existing `ProcessLens.exe` (or `target/release/processlens.exe`)
- Produces: Repeatable external PowerShell measurement script matching `docs/phase1.1/PERFORMANCE_REPORT.md` methodology + published comparison report against all §11 budgets.

- [ ] **Step 1: Write `scripts/bench-native-vs-tauri.ps1`**

Measure for both binaries on the same machine (non-elevated, release builds):
1. Cold start to first painted populated Explorer frame (median of 5 runs).
2. Live Explorer + Process Graph @ `1,000 ms` (30 s window): process count, working set, private bytes, CPU % across all logical cores, threads, handles.
3. High-rate live stress @ `500 ms` (30 s window).
4. Paused idle (30 s window, untouched): CPU %, working set, `repaint_count`, `poll_count` from `--diagnostics`.
5. `--mock` 1,000-row scroll & 120-node pan/zoom frame times (p50/p95).

- [ ] **Step 2: Run the benchmark script and record real numbers in `docs/benchmarks/native-egui-vs-tauri.md`**

Include hardware specs, exact commands, side-by-side table vs. §11 budgets (`1` process, `≤ 70 MB` WS, `≤ 45 MB` private, `≤ 1.5%` CPU @ 1 s, `0` idle repaints/s, `≤ 0.1%` idle CPU, `≤ 400 ms` cold start, `≤ 35 ms` sampler median, `< 16.6 ms` p95 frame time), and explicitly note any missed target or driver quirk.

- [ ] **Step 3: Commit**

```bash
git add scripts/bench-native-vs-tauri.ps1 docs/benchmarks/native-egui-vs-tauri.md
git commit -m "docs(bench): add side-by-side native egui vs Tauri benchmark harness and report"
```

---

### Task 14: Full Parity Audit, Narrator/DPI/WARP Verification & Workspace CI Gate

**Files:**
- Create: `docs/benchmarks/native-parity-checklist.md`

- [ ] **Step 1: Run full automated workspace & legacy Tauri verification**

Run:
```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
Set-Location ui; npm run check; npm test; npm run build; Set-Location ..
```
Expected: ALL PASS with 0 warnings; `crates/app` and `ui/` remain clean and buildable.

- [ ] **Step 2: Execute and record manual acceptance checks in `docs/benchmarks/native-parity-checklist.md`**

Verify and check off every item from spec §7, §9, §10:
- Complete keyboard-only walkthrough (Explorer → Tree mode → Graph → `Outline` → `Why?` focus return → Settings/Glossary/Shortcuts → 6-level `Escape`).
- Windows Narrator + Accessibility Insights pass covering Explorer, Graph Canvas, `Outline`, and modals.
- DPI scaling screenshots/checks at **100%, 125%, 150%, and 200%**.
- Forced WARP software adapter test (no blank window / crash).
- Side-by-side visual comparison against `docs/graph-reactflow-app-dark.png` and `docs/graph-reactflow-app-light-theme.png`.
- Note explicitly that `crates/app` and `ui/` removal + binary rename (`processlens-native` → `processlens`) happen **only** in a separate approved cutover PR.

- [ ] **Step 3: Commit**

```bash
git add docs/benchmarks/native-parity-checklist.md
git commit -m "docs: record native egui parity verification checklist and pre-cutover audit"
```
