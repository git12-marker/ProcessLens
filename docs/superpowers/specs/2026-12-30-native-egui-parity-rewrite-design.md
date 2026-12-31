# ProcessLens — Native `egui` Parity Rewrite Design

- **Date:** 2026-12-30
- **Status:** Approved (2026-12-30)
- **Milestone:** 1 of 3 — Standalone Native Parity Rewrite (v0.1.2 Parity)
- **Author:** ProcessLens Design & Engineering

---

## 1. Executive Summary

ProcessLens v0.1.2 is a privacy-first, read-only Windows process explorer and interactive Process Graph built on a clean Rust backend (`crates/core`, `crates/windows`, `crates/app`) wrapped in a Tauri 2 + Svelte 5 WebView2 shell (`ui/`). This design specifies a standalone **native `egui` (`eframe`) parity rewrite** in a new workspace crate (`crates/native`) that removes HTML/WebView2 dependencies while preserving ProcessLens’s exact UI/UX, functional behavior, interaction semantics, accessibility, and privacy/read-only invariants.

This milestone is strictly scoped to **native parity first**:

1. **Milestone 1 (this spec):** Native `egui` parity rewrite of v0.1.2 alongside the existing Tauri app (`crates/app` + `ui/`), validated against explicit functional, interaction, accessibility, settings-compatibility, and performance benchmarks before cutover.
2. **Milestone 2 (deferred):** **Restart app for Administrator** (opt-in UAC elevation) + **Kill process** (single process / process tree with impact preview and safety guardrails). *Note: “kill a module” is explicitly dropped.*
3. **Milestone 3 (deferred):** **60-tick sparklines** and **Tree CPU / Tree Memory** rollups.

---

## 2. Intent & The Why

The existing Rust inspection engine is already decoupled from HTML and WebView2:

- `crates/core` (~2.7k LOC) is pure, `#![forbid(unsafe_code)]`, platform-independent Rust.
- `crates/windows` (~2.5k LOC) is a read-only native Win32/NT `SystemInspector` implementation.
- `crates/app` (~1.2k LOC) wraps those crates in Tauri 2 IPC, a sampler thread, an LRU roadmap cache, and `settings.json` persistence.

In the measured Phase 1.1 baseline (`docs/phase1.1/PERFORMANCE_REPORT.md`, Windows 11 x64, Intel N150 4-core, 7.75 GB RAM, `explorer.exe` live at a **1,000 ms** interval):

| Metric | Rust backend only | WebView2 children (6) | Total app tree (7 procs) |
| --- | ---: | ---: | ---: |
| Working set | 30.0 MB | 464.9 MB | **494.9 MB** |
| Private bytes | 5.8 MB | 231.3 MB | **237.1 MB** |
| CPU % (all 4 cores) | 0.74% | 3.56% | **4.30%** |
| Threads | 14 | — | **156** |
| Handles | 339 | — | **3,480** |

At a **250 ms** interval, WebView2 children climbed to **268.4 MB private bytes** and **5.95% CPU** (tree total: **8.21% CPU**, **489.4 MB working set**, **3,493 handles**), while the Rust backend remained at **28.4 MB working set / 6.0 MB private bytes**.

Moving off HTML/WebView2 solves two problems at once:

1. **Right-sized resource footprint:** ProcessLens is a diagnostic tool meant to be opened when a PC is slow or constrained. Running a 7-process Chromium engine to display a ~30 MB Rust sampler is disproportionate overhead.
2. **Clean foundation for Milestone 2 (Admin relaunch):** A standalone native `.exe` relaunches elevated as a single process—completely eliminating elevated `msedgewebview2.exe` subprocesses and the `%ProgramData%\ProcessLens\ElevatedWebView2` ACL-isolated User Data Folder workaround proposed in `docs/designs/lag-triage-and-safe-termination.md`.

**Core thesis:** Eliminate HTML and WebView2 reliance while keeping ProcessLens’s React Flow–inspired UI/UX, interaction semantics, evidence-first transparency (**Why?** panels, `Field::Unavailable`), keyboard/screen-reader accessibility, and read-only privacy contract completely intact.

---

## 3. Goals, Non-Goals, and Anti-Goals

### Goals

- **G1 — Full v0.1.2 parity in native Rust (`crates/native`):** Match visual design, functional behavior, interaction semantics, keyboard shortcuts, overlays, error/empty/loading states, and live-tick transitions across Explorer, Process Graph (Canvas & Outline), Inspector, and **Why?** panels.
- **G2 — Pure, renderer-independent domain logic in `crates/core`:** Move graph layout (`layout.ts`), relationship highlighting (`highlight.ts`), Explorer projection/sorting/tree rules (`processes.svelte.ts`), settings schema/validation/masking, roadmap cache/live-tick/search logic, and glossary entries into `#![forbid(unsafe_code)]` `crates/core` with full unit tests.
- **G3 — Unchanged read-only Windows layer:** Preserve `crates/windows` read-only handle rights, offline-only signature verification, and bounded caches without introducing any new OS privileges.
- **G4 — Event-driven, zero-idle-repaint rendering:** Keep sampling and on-demand enrichment off the UI thread with coalesced tick wakeups and zero repaint/polling churn when paused or idle.
- **G5 — Seamless `settings.json` compatibility:** Read, validate, write, and reset the exact v0.1.2 `settings.json` schema and path (`%APPDATA%\app.processlens.desktop\settings.json`) with automated migration and cross-compatibility tests.
- **G6 — Accessibility & keyboard navigation as acceptance gates:** Deliver AccessKit UI Automation parity, full keyboard-only workflows, non-color-only state cues, discrete polite announcements, and verified DPI scaling (100%–200%).
- **G7 — Measured parity & benchmark validation:** Benchmark startup time, CPU, working set, private bytes, threads, handles, idle repaints/sec, and interaction frame times side-by-side against the existing Tauri binary.
- **G8 — Safe side-by-side migration:** Keep `crates/app` and `ui/` untouched, buildable, and passing CI throughout the rewrite until the parity cutover gate is approved.

### Non-Goals (explicitly deferred or out of scope)

- No **Restart app for Administrator** / UAC elevation flow (Milestone 2).
- No **Kill process** / process-tree termination (Milestone 2) and no module unloading (dropped).
- No **60-tick sparklines**, rolling history buffers, or **Tree CPU / Tree Memory** rollups (Milestone 3).
- No removal of `crates/app` or `ui/` during Milestone 1 implementation (cutover is a separate follow-up after parity sign-off).
- No Linux backend, ETW tracing, catalog signatures, process editing, network requests, telemetry, or auto-updater.

### Anti-Goals (failure even if it compiles)

- Treating “looks roughly like v0.1.2” as done while losing interaction semantics (hover-vs-select highlight precedence, exact `Escape` precedence chain, pinned exited process state, ancestor-to-ghost conversion, keyboard-only operation, or Outline/AccessKit parity).
- Shipping default utilitarian gray `egui` styling instead of ProcessLens’s React Flow–inspired dark/light token system (`ui/src/styles/tokens.css`).
- Continuous 60 fps spin-repainting when paused/idle, or running blocking Win32 calls (`WinVerifyTrust`, `EnumProcessModulesEx`, `EnumServicesStatusExW`) on the UI thread.
- Introducing `unsafe`, OS calls, threads, or filesystem I/O into `crates/core`.

---

## 4. Constraints & Preserved Global Invariants

| Boundary | Invariant |
| --- | --- |
| `crates/core` | `#![forbid(unsafe_code)]`; depends only on `serde` and `thiserror`; zero OS calls, zero threads, zero filesystem I/O. Cross-platform Linux/macOS CI checks must stay green. |
| `crates/windows` | Strictly read-only handle rights (`PROCESS_QUERY_LIMITED_INFORMATION` and `PROCESS_QUERY_INFORMATION \| PROCESS_VM_READ`, `bInheritHandle = false`). Baseline `sample_processes()` performs zero enrichment calls. `verify_signature()` never accepts caller-supplied file paths and enforces `WTD_CACHE_ONLY_URL_RETRIEVAL \| WTD_UI_NONE \| WTD_REVOCATION_CHECK_NONE`. Bounded LRU caches (`2_000` file cache, `512` detail cache). |
| Privacy & network | Zero outbound network requests, zero telemetry, zero background updater, zero disk logging of process names, command lines, or paths. Only local UI preferences are written to `settings.json`. |
| Identity & unavailability | Composite key formatted as `{pid}:{creationTimeMs ?? 'unknown'}`. Missing fields represented explicitly as `Field::Unavailable(UnavailableReason)` rather than silent zero/empty defaults. |
| Settings bounds | `refresh_interval_ms`: `None` (paused) or `500..=60_000` ms. `ancestor_depth`: `3..=10` (clamped `1..=32` internally inside `RoadmapOptions::sanitized`). |
| Licensing | All new dependencies added to `crates/native` must be compatible with `MIT OR Apache-2.0`. |
| Target platform | Windows 10 22H2 and Windows 11 (x64, MSVC), Rust edition 2024 (`resolver = "3"`). |

---

## 5. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| --- | --- | --- | --- |
| **`egui` (`eframe` + `wgpu` DX12/WARP + custom token layer)** | Immediate-mode GPU GUI driving `egui_extras::TableBuilder` (virtualized Explorer table) and a custom `egui::Painter` canvas for the React Flow Process Graph, with built-in AccessKit accessibility. | **Pros:** Exact `MIT OR Apache-2.0` license; single small Windows `.exe`; event-driven low idle CPU; mature AccessKit integration; immediate mode eliminates stale DOM/store sync bugs on live ticks; total pixel control over Bézier edges, dot grid, minimap, and cards. **Cons:** Default `egui` looks utilitarian—requires bundling/loading fonts and building a dedicated theme/widget layer mapped 1:1 from `tokens.css`. | **Selected** |
| **`iced`** | Retained Elm-architecture GPU GUI (`State -> Message -> update -> view`) with `cosmic-text` and `tiny-skia` CPU fallback. | **Pros:** `MIT` license; polished out-of-the-box chrome; clean Elm state flow. **Cons:** No mature built-in multi-column virtualized sortable table; hybrid interactive cards over a Bézier canvas take more plumbing; Windows UI Automation/Narrator support is less mature than `egui` + AccessKit. | Rejected |
| **`gpui`** | Zed’s retained GPU engine using DirectX + DirectWrite and CSS/flexbox-like styling. | **Pros:** Highest visual ceiling; closest 1:1 CSS/DirectWrite translation. **Cons:** Pre-1.0, fast-moving API; heavy dependency/compile footprint; `Apache-2.0`-only (not dual `MIT OR Apache-2.0`); immature Windows screen-reader/AccessKit support. | Rejected |

**Also ruled out:**

- **Slint:** GPLv3 licensing conflicts with `MIT OR Apache-2.0` unless taking commercial or attribution terms; custom pan/zoom node graphs are awkward.
- **WinUI 3:** Heavy WinAppSDK runtime dependency and rough pure-Rust authoring ergonomics.
- **GTK / Qt:** Large Windows DLL bundles that trade away the single-binary advantage.

---

## 6. Workspace & Crate Architecture

```mermaid
flowchart LR
    subgraph NativeApp["crates/native (new — eframe/egui)"]
        UI["UI Thread (eframe::App)<br/>Explorer, Graph Canvas, Outline,<br/>Inspector, Overlays, AccessKit"]
        SAMPLER["processlens-sampler thread<br/>Condvar-gated, zero polling when paused"]
        WORKER["processlens-worker thread<br/>QuickDetail, Roadmap build, WinVerifyTrust<br/>(monotonic gen-token drop)"]
        PERSIST["persistence.rs<br/>Atomic settings.json R/W"]
    end

    CORE["crates/core (#![forbid(unsafe_code)])<br/>Models, diff, tree, build_roadmap,<br/>layout, highlight, explorer, settings,<br/>roadmap_runtime, glossary"]
    WIN["crates/windows (read-only)<br/>WindowsInspector, offline WinVerifyTrust,<br/>bounded LRU caches"]
    LEGACY["crates/app + ui/ (unchanged)<br/>Tauri 2 + Svelte 5 kept buildable<br/>until parity cutover gate"]

    UI <-->|"Latest snapshot / coalesced tick<br/>+ ctx.request_repaint()"| SAMPLER
    UI <-->|"EnrichmentRequest / Result<br/>+ ctx.request_repaint()"| WORKER
    UI --> PERSIST
    UI --> CORE
    SAMPLER --> CORE
    SAMPLER --> WIN
    WORKER --> CORE
    WORKER --> WIN
    PERSIST --> CORE
    LEGACY -.-> CORE
    LEGACY -.-> WIN
```

### 6.1 Pure Modules Added to `crates/core` (`#![forbid(unsafe_code)]`)

Moving pure frontend domain logic out of TypeScript and into `crates/core` ensures exact behavioral parity, fast cross-platform tests, and reuse by Milestones 2 and 3.

| New module | Source ported from | Responsibilities & key types |
| --- | --- | --- |
| `crates/core/src/layout.rs` | `ui/src/lib/roadmap/layout.ts` + `layout.test.ts` | Deterministic 3-column layout (`Origin -> Focus -> Children & dependencies`). Exports `GraphLayoutMode::{Standard, Crescent}`, `LayoutNodeKind`, `LayoutRegion`, `LayoutNode`, `LayoutEdge`, `LayoutColumns`, `LayoutBounds`, `LayoutResult`, `LayoutFilters`, `LayoutOptions`, exact `LAYOUT_CONSTANTS`, and `layout_roadmap()`. Supports both standard 2-column hub grid and crescent arc layouts, `MAX_VISIBLE_CHILDREN = 8`, `MAX_HUB_ITEMS = 12`, and left-to-right `nav_order`. |
| `crates/core/src/highlight.rs` | `ui/src/lib/roadmap/highlight.ts` + `highlight.test.ts` | Directed adjacency builder and ancestor/descendant highlight walker bounded by visited sets (cycle-safe). Exports `RelationshipGraph`, `RelationshipHighlight`, `build_relationship_graph()`, `resolve_highlight_anchor()` (hover overrides selection), and `compute_relationship_highlight()`. |
| `crates/core/src/explorer.rs` | `ui/src/lib/stores/processes.svelte.ts` + `ExplorerView.svelte` + `processes.test.ts` | Pure Explorer projection and diff helpers: `SortColumn::{Name, Pid, Ppid, Cpu, Memory, StartTime}`, `SortDirection::{Asc, Desc}`, `QuickFilter::{All, ActiveCpu, Inspectable, Protected}` (moved out of `ExplorerView.svelte`), `TableDisplayRow::{Process, Group}`, `ORPHAN_GROUP_ID`, `apply_diff_to_map()`, `project_explorer_rows()`. Enforces case-insensitive search (name/PID/PPID/path), tree-mode anti-PID-reuse (`p_start <= c_start + TIMESTAMP_TOLERANCE_MS`, using `crates/core::tree::build_pid_index` first-record-wins consistently), cycle guard, depth cap `10`, search-in-tree promotion (a matching child whose valid parent is filtered out is promoted to `roots`, not `orphans`), stable PID tie-break (ASCII case-insensitive name sort in dep-free core; unavailable `cpu`/`memory` sort as `-1` first in asc; missing `creation_time_ms` sorts as `i64::MAX` last in asc), orphan group `"Parent exited or unknown"`, `Cpu -> StartTime asc` auto-switch when entering tree mode, and true flat projection (`depth = 0`) when `QuickFilter != All`. |
| `crates/core/src/settings.rs` | `crates/app/src/dto.rs` + `ui/src/lib/stores/settings.svelte.ts` | Pure `ThemeSetting::{Dark, Light, System}`, `DensitySetting::{Compact, Comfortable}`, `AppSettings` (exact camelCase JSON parity with `SettingsDto`, `#[serde(default)]` — note `crates/app/src/dto.rs::SettingsDto` does not currently derive `#[serde(default)]`), `SettingsError`, `validate()`, `SensitiveKind::{Path, Command, User}`, and `mask_sensitive()`. Zero filesystem I/O. |
| `crates/core/src/roadmap_runtime.rs` | `crates/app/src/roadmap_service.rs` + `ui/src/lib/stores/roadmap.svelte.ts` | Pure `RoadmapCache` (LRU cap `10`, historical fallback when cached focus exits), `apply_tick_to_roadmap()` (focus exit → `Historical`; ancestor exit → `MissingParent` ghost with `key = None` + `Inferred(ParentExited)` edge; child exit → dimmed with `exited_at_ms` or omitted per `show_exited_children`; focus CPU subtitle update preserving `(access denied)` / `(identity unverified)` suffixes without shifting layout), `get_node_by_id()` / `get_edge_by_id()` synthesis (preserving `e:` model edge IDs vs `edge:` synthesized hub/item/overflow edge IDs for **Why?** panels), `NodeSearchMatch`, and `search_roadmap_nodes()` (up to 40 matches covering `remote_port`, `company_name`, and service `state`, plus collapsed-hub / overflow reveal hints and owning-hub highlighting). |
| `crates/core/src/glossary.rs` | `ui/src/lib/glossary.ts` | All 20 `GlossaryEntry` items and case-insensitive `filter_glossary(query)` helper. |

**Coexistence note for `crates/app`:** `crates/app` continues to compile untouched; it does not need to be refactored onto the new `crates/core` modules until cutover (though `crates/app/src/dto.rs::SettingsDto` compatibility is directly asserted in migration tests).

### 6.2 New Crate: `crates/native`

- **Binary target:** `[[bin]] name = "processlens-native"` (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in release). Renamed to `processlens` only at the post-parity cutover PR.
- **Dependencies:** `eframe` (with `default-features = false`, `wgpu` DX12-only features to avoid Vulkan/GL/naga bloat, `accesskit`), `egui`, `egui_extras` (for `TableBuilder`), `processlens-core`, `processlens-windows` (on Windows), `arboard` (or direct Win32 clipboard API for `Result`-checked copy feedback), `image` (or minimal PNG decoder for bundled `32x32` / `128x128` icon & top-bar logo), `serde_json`, and minimal Win32 calls via `windows` crate (matching workspace `0.101`, strictly isolated from any older transitive `windows` version used by `eframe`/`wgpu`) for:
  - `%APPDATA%` path resolution (`SHGetKnownFolderPath(FOLDERID_RoamingAppData)` or `APPDATA` env fallback).
  - Windows system theme detection (`AppsUseLightTheme` registry read for `ThemeSetting::System`).
  - OS reduced-motion detection (`SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)`).
  - Local timezone conversion for `TimestampMs` (`HH:MM`, `Mon D`, `HH:MM:SS`).
  - Atomic settings file replacement (`ReplaceFileW` or `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`).
  - Diagnostics / benchmark stats (memory working set / private bytes measured externally via PowerShell script, matching Phase 1.1 methodology).

#### Internal Architecture of `crates/native`

1. **`backend.rs` — Sampling & Async Enrichment Coordinator**
   - Holds `Arc<dyn SystemInspector>` (verified object-safe at `crates/core/src/inspector.rs:34-42`; `WindowsInspector` on Windows, or a dynamic `DemoMockInspector` wrapper inside `crates/native` when launched with `--mock` reproducing `ui/src/lib/mockData.ts` jitter, exit events, `Code.exe` overflow, PID reuse, `svchost.exe` 4 services, `MsMpEng.exe` protected, and offline signature states).
   - **`"processlens-sampler"` thread:**
     - Takes one immediate baseline snapshot on startup (matching `AppState::new`).
     - Loops with a `Condvar` + `wait_timeout`. While `paused == true` or `interval_ms == None`, it blocks indefinitely with **zero OS polling calls**.
     - Computes `SnapshotDiff` via `processlens_core::diff_rows`, swaps the latest snapshot/diff under a brief `Mutex`, increments monotonic `seq` and atomic `sample_duration_ms`, and calls `egui_ctx.request_repaint()`.
     - **Coalescing:** Stores the latest snapshot and coalesced diff atomically so slow frames never cause unbounded queue growth or lag.
   - **`"processlens-worker"` thread (single dedicated background worker):**
     - Processes bounded on-demand requests from an `mpsc::Sender<WorkerRequest>`:
       - `FetchDetail { gen, key }` → `inspector.quick_detail(&key)`
       - `BuildRoadmap { gen, key, options, mode, refresh, snapshot_rows, sampled_at_ms, monitoring_started_at_ms }` → `RoadmapCache::build_or_get`
       - `VerifySignature { gen, key }` → `inspector.verify_signature(&key)`
     - **Pre-execution cancellation:** Checks an `AtomicU64` latest-gen token per slot **inside the worker before starting** each queued job (not only discarding stale responses on the UI thread) to eliminate head-of-line queue buildup during rapid clicking.
     - UI stores `SignatureInfo` keyed by `ProcessKey` (fixing v0.1.2's bug where `goBack()` / `jumpToBreadcrumb()` could display the previous process's signature).
     - Calls `egui_ctx.request_repaint()` when a response is ready.
   - Clean shutdown on `eframe::App::on_exit`: signals `stop = true` on both sampler `Condvar` and worker channel, drops sender, and joins sampler cleanly; worker join uses a bounded wait (detaching on timeout only if an in-flight `WinVerifyTrust` call blocks window close).

2. **`persistence.rs` — Settings Storage**
   - Resolves `<roaming_app_data>\app.processlens.desktop\settings.json` (fallback `<temp_dir>\processlens\settings.json`), matching Tauri’s `app_config_dir()` byte-for-byte.
   - Loads via `serde_json::from_str::<AppSettings>` + `validate()`. Missing, unreadable, or invalid files fall back cleanly to `AppSettings::default()` without overwriting the file on disk until the user explicitly saves.
   - Saves atomically using a **unique temp file** (`settings.<pid>.<counter>.tmp`) + `ReplaceFileW` / `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` (avoiding `remove_file` + `rename` missing-file windows or `ERROR_SHARING_VIOLATION` collisions when Tauri v0.1.2 and `processlens-native` run concurrently).
   - Reset removes `settings.json` if present and returns defaults.

3. **`theme.rs` — React Flow Token System & Fonts**
   - Defines `ThemeTokens` structs for **Dark** and **Light** mapped 1:1 from `ui/src/styles/tokens.css`:
     - Dark: `paper #141414`, `paper_2 #111111`, `paper_3 #1e1e1e`, `paper_elevated #1a1a1a`, `paper_hover #2b2b2b`, `rule #262626`, `rule_strong #3c3c3c`, `ink #f8f8f8`, `ink_2 #b3b3b3`, `ink_3 #8a8a93`, `signal #3b82f6`, `signal_hover #60a5fa`, `danger #f87171`, quiet gray semantic states (`reported #a3a3a3`, `inferred #8f8f8f`, `unavailable #5f5f5f`, `exited #7c7c7c`).
     - Light: `paper #fafafa`, `paper_2 #ffffff`, `paper_3 #f1f1f2`, `paper_elevated #ffffff`, `paper_hover #f1f1f2`, `rule #e6e6e9`, `rule_strong #d4d4d8`, `ink #18181b`, `ink_2 #52525b`, `ink_3 #66666f`, `signal #2563eb`, `signal_hover #1d4ed8`, `danger #dc2626`, quiet gray semantic states (`reported #8a8a93`, `inferred #7c7c85`, `unavailable #a1a1aa`, `exited #9898a0`).
     - Spacing scale (`4, 8, 12, 16, 20, 24, 32`), radii (`4, 6, 8, 10, pill`), chrome heights (`topbar 46`, `statusbar 28`), density row heights (`compact 28`, `comfortable 36`).
   - **Font loading chain (Windows 10 & 11 safe, static weights + Unicode fallback):**
     - Prefer static weight files so bold/semibold render sharply in `egui` (`ab_glyph` does not reliably instantiate variable font axes in `SegUIVar.ttf`): `%SystemRoot%\Fonts\segoeui.ttf` + `segoeuib.ttf` / `seguisb.ttf` (with safe fallback if absent).
     - Mono (for PIDs, CPU, memory, timestamps, paths, command lines, badges, tabular numeric alignment): `%SystemRoot%\Fonts\CascadiaMono.ttf` → `%SystemRoot%\Fonts\consola.ttf` (`Consolas`) → default monospace fallback.
     - Append lightweight international/CJK fallback font lookup (e.g., `malgun.ttf` / `msyh.ttc` / `seguisym.ttf` if present, loaded lazily or on demand) so non-Latin process names/paths render instead of tofu boxes without blowing the 400 ms startup budget.
     - Explicitly disable `egui`'s default `zoom_with_keyboard` (`Ctrl+=`/`Ctrl+-`/`Ctrl+0`) so it never collides with Process Graph zoom/fit shortcuts.
   - **OS preference integration:** Queries `AppsUseLightTheme` for `ThemeSetting::System` and `SPI_GETCLIENTAREAANIMATION` for OS reduced motion on startup and when `ctx.input(|i| i.focused)` transitions `false -> true` (note: live OS theme changes while unfocused require `WM_SETTINGCHANGE`, recorded in R16).

4. **`icons.rs` — Crisp Vector Icons**
   - Small, zero-asset `Painter` vector icon renderer matching the icon names in `ui/src/components/Icon.svelte` (`list`, `map`, `search`, `close`, `lock`, `eye`, `eye-off`, `sun`, `moon`, `book`, `keyboard`, `settings`, `shield-off`, `play`, `pause`, `refresh`, `arrow-up`, `arrow-down`, `arrow-left`, `arrow-right`, `chevron-left`, `chevron-right`, `chevron-down`, `check`, `help`, `clock`, `alert`, `info`, `copy`, `cpu`, `layers`, `globe`, `server`, `plus`, `minus`, `fit`, `center`, `sidebar`).
   - Scales cleanly across 100%–200% DPI with zero bitmap blur.

5. **`app.rs` & `views/*` — UI Layer**
   - `top_bar.rs`: Brand logo (`crates/app/icons/128x128.png` or `32x32.png` embedded via `include_bytes!`), view tabs (`Explorer`, `Graph: <name> (<pid>)`), `No network` pill, quick theme toggle, Glossary/Shortcuts/Settings buttons.
   - `status_bar.rs`: Process count, Live rate / Paused timestamp pill, privilege/read-only label (`Standard user — read-only` or `Elevated — read-only`), `Hide sensitive values` toggle, version string (`v0.1.2`).
   - `explorer.rs`: Toolbar (search, 4 quick filter chips with counts, Tree mode checkbox, refresh interval dropdown, Pause/Resume button, manual refresh button), resizable split (`ProcessTable` via `egui_extras::TableBuilder` + `ExplorerDetails` pane `300..=480` px, default `364` px).
   - `process_graph.rs`: 2-bar header (Back/Explorer button, breadcrumb trail, Live/Paused/Historical pill, Find node/item search popover with Reveal badges, `Standard | Crescent` toggle, `Canvas | Outline` toggle, Refresh button, Inspector toggle), context strip (summary sentence + 4 filter chips with counts), historical exit banner, dismissible hint banner, fixed legend bar, resizable Inspector split (`300..=520` px, default `380` px).
   - `graph_canvas.rs`: Custom `egui::Painter` interactive canvas implementing dot-matrix background, world-space column labels, cubic Bézier edges + arrowheads + hover dash + unscaled edge-label pill, node cards for all 7 `LayoutNodeKind` variants (`focus`, `ancestor`, `child`, `ghost`, `overflow`, `hub`, `hubItem`), relationship highlight dimming, unscaled selected-card toolbar, `178x112` interactive minimap, vertical viewport controls, and right-click / `Shift+F10` context menu.
   - `graph_outline.rs`: Accessible card-based Outline view representing the exact same `RoadmapModel` and filter state.
   - `graph_inspector.rs`: 5-tab virtualized Inspector (`Details`, `Children`, `Modules`, `Network`, `Services`) with per-tab filter, `svchost` shared-services notice, distinct `Not visible` vs `None observed` states, Launch Facts, copy actions, and offline `Verify sig`.
   - `overlays.rs`: `WhyPanel` modal, `SettingsModal`, `ShortcutsModal`, `GlossaryDrawer` (right-side drawer).

---

## 7. Explicit Parity Criteria

Visual resemblance alone is **not** sufficient. Every item below must pass in the native `egui` build before Milestone 1 is signed off.

### 7.1 Shell & Chrome

- [ ] Window launches at `1360×880` (`min 1024×640`), resizable, title `ProcessLens`, with native taskbar/titlebar icon.
- [ ] Top bar displays embedded ProcessLens logo mark, `Explorer` tab, `Graph: <name> (<pid>)` tab (disabled with tooltip when no process is available), `No network` pill, quick dark/light toggle, Glossary, Shortcuts, and Settings buttons.
- [ ] Status bar displays live formatted process count, Live rate (`2/s`, `1/s`, `1/2s`, `1/5s`) or Paused timestamp pill, privilege label (`Standard user — read-only` or `Elevated — read-only`), `Hide sensitive values` toggle, and version (`v0.1.2`).
- [ ] Light, dark, and `Follow Windows` system themes apply consistently across every view and overlay using `tokens.css` colors (no default gray `egui` leaks).
- [ ] Density switches cleanly between `Compact` (28 px rows) and `Comfortable` (36 px rows).

### 7.2 Explorer

- [ ] On startup, automatically selects the first accessible process with `pid > 4` (falling back to the first row) if nothing is selected.
- [ ] Search filters case-insensitively by `name`, `pid`, `ppid`, or available `image_path`; includes clear button.
- [ ] Quick filter chips: `All` (with total unfiltered count), `Active CPU` (`>= 0.1%`), `Inspectable` (`access == Accessible`), and `Protected` (`access != Accessible`, with post-search count matching v0.1.2 when `> 0`).
- [ ] Tree mode checkbox enables parent–child indentation with vertical guide lines, expand/collapse chevrons, anti-PID-reuse check (`parent_start <= child_start + 1000`, using `build_pid_index` first-record-wins), collapsible `"Parent exited or unknown"` orphan group with count, search-in-tree promotion (matching child whose valid parent is filtered out appears under `roots`), and auto-switches sort from `CPU %` to `Start time` ascending. Tree hierarchy flattens (`depth = 0`) while a quick filter other than `All` is active (fixing v0.1.2's stale indentation quirk).
- [ ] 6 sortable columns (`Name`, `PID`, `PPID`, `CPU %`, `Memory`, `Start time`) with ascending/descending arrows, default direction (`asc` for text/PID/PPID, `desc` for CPU/Memory/Start time), stable PID tie-break, unavailable `cpu`/`memory` sorting as `-1` (first in asc) and missing `creation_time_ms` sorting as `i64::MAX` (last in asc), right-aligned tabular numerals, inline CPU bar (`> 0.05%`, stronger tint `>= 20%`), lock icon for `accessDenied`, masked row tooltips when `hide_sensitive_values` is on (fixing v0.1.2's unmasked tooltip leak), and private-working-set fallback to working set in the table `Memory` column.
- [ ] Virtualized table scrolls smoothly at 1,000+ rows (via `egui_extras::TableBuilder::body(...).rows(...)`).
- [ ] Refresh interval selector (`0.5 s`, `1 s`, `2 s`, `5 s`, `Paused`, plus a visible custom option if `settings.json` holds another valid value in `500..=60_000` ms such as `10000`), Pause/Resume button, and manual Refresh button.
- [ ] Resizable Details pane (`300..=480` px, default `364` px) with keyboard-accessible separator (`ArrowLeft`/`ArrowRight`).
- [ ] Pinned exited process state: if selected process exits, it stays visible with `"<name> exited at <time>. Showing last observed values."` banner until selection changes.
- [ ] Details pane shows: `Open Process Graph` button, 3 metric cards (`CPU`, `Private WS` showing `—` when unavailable with no working-set fallback, `Commit`), Identity & Origin (clickable parent link matching exact `ProcessKey` — never falling back to bare `pid` as in v0.1.2 — + state chip + `Why?`, User, Elevation, Session, Image path with copy button), Command line with copy button (hidden/masked when `hideSensitiveValues` is on), offline `Verify` signature button + result chip/note + retry on error, unverified File Metadata (`Company`, `Product`, `Version`), and loading/error/retry/empty states.
- [ ] Copy feedback uses `Result`-checked clipboard writes (via `arboard` / Win32 clipboard, not fire-and-forget `ctx.copy_text()`), shows `"Copied"` / check icon temporarily (~1.6 s) on success, and triggers a polite announcement (`"<label> copied."` or `"Could not copy <label>."`); copy buttons are hidden when `hideSensitiveValues` is active.
- [ ] Exact numeric/timestamp formatting parity with `ui/src/lib/types.ts`: `format_bytes` (binary 1024-based; `< 100 MB` 1 decimal, `>= 100 MB` 0 decimals, GB 2 decimals), `format_cpu` (`< 0.05` → `"0.0%"`, `>= 100` → `"100%"`), `format_base_address` (`0x{addr:012X}`), local-timezone `format_start_time` (`HH:MM` today vs `Mon D`), `format_time` (`HH:MM:SS`), and `format_date_time`.

### 7.3 Process Graph — Canvas

- [ ] Deterministic 3-column layout matching `layout.ts` coordinates (`Standard` 2-col hub grid and `Crescent` right-bulging arc).
- [ ] Dual-scale dot grid (minor `20 * zoom`, min `10` px; major `5×` minor) tracking pan and zoom.
- [ ] World-space column headers (`Origin`, `Focus`, `Children & dependencies`).
- [ ] Pan (left-drag on background), scroll zoom anchored to cursor (or viewport center when hovering minimap), zoom bounds `0.35×..=1.85×`, wheel factor `1.12×`, button/key factor `1.18×`.
- [ ] Cubic Bézier edges (flattened to polylines in `egui::Painter`) with directional arrowheads and 3 distinct non-color-only styles: solid (`reportedByWindows`), dashed `5 5` (`inferred`), dotted `1.5 4` (`unavailable`).
- [ ] Edge hover shows blue animated dash (static when `reduceMotion` is on) and an unscaled floating label pill clamped inside the viewport. Clicking an edge (zoom-normalized curve-distance hit testing with node occlusion) opens its **Why?** modal.
- [ ] Focus card displays live CPU/memory read directly from current `ProcessState` (falling back from `private_working_set_bytes` to `working_set_bytes`).
- [ ] Relationship highlight precedence: hovered node previews its visible ancestors, descendants, and connecting edges; otherwise selected node holds the highlight. Unrelated nodes and edges remain readable but dimmed (search matches—including the owning hub card for `hubItem` matches—are never dimmed). Clearing via `Esc` or background click (`pointer move <= 4 px`) transitions smoothly (instant when `reduceMotion` is on).
- [ ] Focus switch auto-fits immediately (`pad 44`, zoom clamp `[0.35, 1.04]`). Hub expansion or layout switch auto-fits smoothly over `200 ms` cubic ease-out (instant when `reduceMotion` is on) **only** if graph bounds clip past a `24 px` viewport margin.
- [ ] Unscaled Selected-Card Toolbar floats above (or below if `< 42 px` from top) the selected card with `Focus`, `Expand`/`Collapse`, and `Why` buttons (hidden while panning; `Why` also works for `overflow` nodes).
- [ ] Minimap (`178×112` px) shows scaled nodes colored by tone (focus/reported/inferred/unavailable/exited/overflow/hub/hubItem), darkened exterior mask, viewport rectangle, and supports click/drag panning.
- [ ] Vertical viewport controls: Zoom in (`+`), Reset zoom (`%` button → `100%`), Zoom out (`-`), Fit graph (`0`), Center on focus (`[0.85, 1.05]` clamp), Lock/Unlock pan & zoom, Show/Hide minimap.
- [ ] Right-click and `Shift+F10` / `ContextMenu` open a clamped card menu (`Make focus`, `Expand items` / `Collapse items` shown **only** when `!preview_items.is_empty()`, `Center in view`, `Why is this here?`).
- [ ] Double-click a non-focus process card recenters on it; double-click empty background fits graph.
- [ ] Dismissible hint banner and fixed legend bar below the canvas.
- [ ] Narrow window default ancestor depth: when viewport width `< 1200 px`, initial default depth caps at `min(3, settings.ancestor_depth)` (user can still extend via `Show more ancestors`).
- [ ] Clicking a `hub` toggles expansion only when `!preview_items.is_empty()` and always opens its matching Inspector tab; clicking a `hubItem` selects its parent hub.

### 7.4 Process Graph — Header, Outline, Inspector, & Live Updates

- [ ] Back/Explorer button + interactive breadcrumb trail + Live/Paused/Historical status pill.
- [ ] Search popover (`Find node or item…`) lists up to 40 matches across focus, ancestors, children, overflow children, modules (`name`/`path`/`company_name`), network endpoints (`protocol`/`local`/`remote`/`remote_port`/`state`), and services (`service_name`/`display_name`/`state`), with `Reveal` badges that expand collapsed hubs or open the matching Inspector tab (including items beyond `MAX_HUB_PREVIEW_ITEMS` = 12).
- [ ] Context strip shows summary sentence + 4 toggleable filter chips (`Children`, `Modules`, `Network`, `Services`) with counts.
- [ ] Outline view shows the exact same semantic model (Focus, Origin + `Show more ancestors`, Children + `Reveal all`, Modules/Network/Services hubs + `Inspect list` + `Why?`, filter-restore buttons when hidden, Observation Limits).
- [ ] Resizable Inspector (`300..=520` px, default `380` px) with 5 tabs (`Details`, `Children`, `Modules`, `Network`, `Services`), per-tab filter reset on tab switch, virtualized `44 px` rows handling 1,200+ modules / 300+ endpoints / 250+ children without jank, `svchost` multi-service callout, distinct `Not visible` vs `None observed` states, Focus action on child rows, Launch Facts (`user`, `elevation`, `image_path`, `signature`, `command_line` when available — matching v0.1.2 Inspector; `session_id`/`start_time_ms`/`file_metadata` live in Explorer Details) + copy + `Verify sig` (scoped strictly per `ProcessKey`, with retry on `signatureError`).
- [ ] Live tick updates (applied to the active roadmap; also refreshed/reconciled when switching back to the Graph tab so returning from Explorer never shows silent drift):
  - Focus exit → switches graph to `Historical` mode, shows exit banner, announces exit time.
  - Ancestor exit → converts ancestor node to `MissingParent` ghost (`key = None`, updated label) and edge to `Inferred(ParentExited)`.
  - Child exit → marks child exited/dimmed with `exited_at_ms` when `show_exited_children == true`, or omits exited children and their `child_edges` (updating `total_children_count` and `summary_sentence` without promoting overflow or shifting surviving child slots) when `show_exited_children == false`, applied immediately on Settings toggle. *(Codebase note: in v0.1.2 `showExitedChildren` is saved in `settings.json` and shown in `SettingsModal.svelte` but unused in `roadmap.svelte.ts` — wiring it as above is recorded as a Minor call in §14.)*
  - Focus CPU delta → updates focus subtitle while preserving `(access denied)` / `(identity unverified)` suffixes and without shifting any node coordinates.

### 7.5 Overlays & Complete Keyboard Shortcut Parity

All single-character shortcuts are suppressed when a text input has focus. When a modal/drawer (`Settings`, `Why?`, `Glossary`, `Shortcuts`) is open, view/navigation shortcuts (`/`, `Ctrl+F`, `Ctrl+Enter`, `Alt+Left`, `?`, `W`, `R`, `+`/`-`/`0`) are suppressed so modals stay cleanly stacked and focused.

| Shortcut | Action |
| --- | --- |
| `/` or `Ctrl+F` | Focus search in active view (Explorer or Process Graph) |
| `Ctrl+R` | Pause or resume live updates (announces state) |
| `Ctrl+Enter` | Open Process Graph for selected process |
| `W` | Open **Why?** modal for selected graph node (or focus) |
| `Alt+Left` or `Backspace` | Go back in Process Graph history (when history exists) |
| `Esc` | Exact 6-level precedence (intercepted before `TextEdit` consumes it): (1) close graph context menu → (2) close `Why?` modal (restoring focus to trigger) → (3) close Settings / Glossary / Shortcuts → (4) blur focused search input → (5) clear graph highlight (selection or hover) → (6) return from Process Graph to Explorer |
| `ArrowUp` / `ArrowDown` | Navigate Explorer rows (skipping group header rows when moving) or graph nodes |
| `ArrowLeft` / `ArrowRight` | Navigate graph nodes (`nav_order`) or resize focused split separator |
| `Enter` | Explorer: open Graph on focused row (or toggle group row). Graph: toggle focused hub. |
| `Space` | Toggle focused group row (Explorer) or focused hub card (Graph). |
| `R` | Recenter Process Graph on selected process node (when not focus) |
| `+` / `=` / `-` | Zoom Process Graph in or out (when unlocked; `egui` default `zoom_with_keyboard` disabled) |
| `0` | Fit Process Graph to view |
| `?` | Toggle Keyboard Shortcuts modal |
| `Shift+F10` / `ContextMenu` | Open card context menu on focused graph node (also documented in native Shortcuts modal) |

---

## 8. Repaint Discipline & Sampling Responsiveness

`eframe` runs in **pure reactive mode** (never unconditional `ctx.request_repaint()`):

1. **Idle / Paused state:** When `paused == true` or `interval_ms == None` and the user is not interacting, the sampler thread sleeps on its `Condvar` (0 OS polling calls) and the UI thread issues **0 repaints/sec**.
2. **Live sampling:** `"processlens-sampler"` wakes the UI via `ctx.request_repaint()` strictly once per tick after updating shared state. If the UI is briefly busy (e.g., dragging a splitter), multiple pending ticks coalesce cleanly without queuing unbounded work.
3. **Background enrichment:** `"processlens-worker"` calls `ctx.request_repaint()` strictly once per completed response.
4. **Finite animations:**
   - Smooth `fitView` (`200 ms`): requests repaints only while `elapsed < 200 ms` and `!reduce_motion`, snapping immediately once finished.
   - Hovered edge animated dash: requests `request_repaint_after(33 ms)` (~30 fps, crisp and cheap) **only** while an edge is actively hovered and `!reduce_motion`; stops the instant the pointer leaves.
5. **Instrumentation:** Lightweight atomic counters (`repaint_count`, `tick_count`, `last_sample_duration_us`, `worker_drops`) exposed behind a `--diagnostics` flag (or debug stderr summary on exit when `--bench-exit-after <secs>` is passed) so automated tests and benchmarks can assert **0 idle repaints** and **zero dropped UI frames**.

---

## 9. Settings Compatibility & Migration Strategy

### Path & Schema

- **Exact file path:** `<FOLDERID_RoamingAppData>\app.processlens.desktop\settings.json` (fallback `<temp_dir>\processlens\settings.json`), identical to Tauri v0.1.2.
- **Exact JSON keys (camelCase):**
  ```json
  {
    "theme": "dark",
    "density": "compact",
    "reduceMotion": false,
    "refreshIntervalMs": 1000,
    "startPaused": false,
    "ancestorDepth": 5,
    "showExitedChildren": true,
    "hideSensitiveValues": false
  }
  ```
- **Forward/backward resilience:** `AppSettings` derives `#[serde(default)]`, ignores unknown extra JSON fields by default (preserving compatibility with future v0.2/v0.3 files), and validates `refreshIntervalMs` (`None` or `500..=60_000`) and `ancestorDepth` (`3..=10`).

### Transactional Settings UX (Intentional Improvement Over v0.1.2)

Unlike v0.1.2 (where visual toggles persisted immediately and bypassed `Cancel`, and changing `refreshIntervalMs` in Settings did not update the live sampler), the native app implements consistent transactional `Save`/`Cancel` behavior:

- **Visual settings (`theme`, `density`, `reduceMotion`, `hideSensitiveValues`):** Preview immediately while the Settings modal is open; clicking `Cancel` (or closing via `Esc`) restores all prior values cleanly without touching disk.
- **`Save`:** Persists the complete settings transaction atomically to `settings.json`.
- **`refreshIntervalMs`:** Updates the running sampler interval immediately after `Save` (leaving the paused state intact only if explicitly set to `Paused` / `None`, or resuming/applying the new interval cleanly).
- **`ancestorDepth` and `showExitedChildren`:** Apply immediately after `Save` (updating any open Process Graph).
- **`startPaused`:** Persisted for next launch only (does not pause the current running session).

### Migration Test Matrix (automated in `crates/core` and `crates/native`)

1. **Verbatim v0.1.2 fixture:** Load a fixture generated from `crates/app/src/dto.rs::SettingsDto` → exact field match.
2. **Partial JSON:** Missing one or more keys → missing fields receive exact defaults, present fields preserved.
3. **Unknown future fields:** Extra keys (e.g., from a newer version) → deserializes cleanly without error.
4. **Out-of-range values:** `refreshIntervalMs: 100`, `refreshIntervalMs: 999999`, `ancestorDepth: 1`, `ancestorDepth: 50` → rejected by `validate()`; loader falls back cleanly to defaults without crashing or corrupting disk state.
5. **Corrupt JSON / missing file:** Returns defaults gracefully without throwing or overwriting disk until explicit save.
6. **Cross-format fixture parity (without modifying `crates/app`):** Verify `crates/native::persistence::save_to_path` and `load_from_path` against a checked-in verbatim v0.1.2 `settings.json` fixture matching `crates/app/src/dto.rs::SettingsDto` field-for-field, keeping `crates/app` completely untouched during Milestone 1. (Direct in-process `crates/app` ↔ `crates/native` round-trip test is deferred or run only if `crates/app` exposes a library target at cutover.)
7. **Reset:** Deletes `settings.json` and returns defaults.

---

## 10. Accessibility & Keyboard Navigation Acceptance Criteria

Accessibility is a **release-blocking acceptance criterion**, not optional polish.

1. **AccessKit UI Automation tree & early vertical-slice prototype (Approved Option 1):** Enabled in `eframe` on Windows. Prototype custom `accesskit::Node` integration (`Table` / `Row` / `Cell` / `ColumnHeader` / sort direction / row count / selected state + `Live::Polite` discrete status node) directly on top of `egui_extras::TableBuilder` in the **first vertical slice**, and test directly with **Windows Narrator** and **Accessibility Insights** before committing to the approach for the remaining views.
   - **Stop-and-Reassess Gate:** If the `TableBuilder` + custom AccessKit prototype proves unreliable with Windows Narrator, **stop and reassess** rather than silently reducing Explorer accessibility.
   - Every interactive control (tabs, filter chips, table rows, sort headers, graph cards, edges, Outline actions, modals, drawers, splitters) must expose accurate role, accessible name, checked/selected/expanded state, and value.
2. **Non-color-only state encoding:** Every semantic state pairs **icon + text label + shape/dash style** (solid vs dashed vs dotted edges; lock icon for `accessDenied`; clock icon for exited; check/help icons for reported/inferred).
3. **Contrast:** Verified WCAG 2.2 AA contrast ratios across both dark and light tokens from `tokens.css` (note: check `ink_3` muted labels against `paper_3` / `paper_hover` surfaces during implementation and flag any pair falling below 4.5:1 without silently changing brand polarity).
4. **Keyboard-only acceptance walkthrough:** Complete end-to-end flow using zero mouse input:
   - Launch → navigate Explorer rows with arrows → search (`/`) → toggle Tree mode → open Process Graph (`Ctrl+Enter`) → switch to `Outline` → inspect hub list & open **Why?** (`W`) → close with `Esc` (verify focus returns to trigger) → open Settings/Shortcuts/Glossary → verify `Esc` precedence chain.
5. **Discrete polite announcements:** Status changes (pause/resume, manual refresh, copy succeeded/failed, signature check completed, selected process exited, focus process exited) announce through AccessKit live-region / status announcements. **Never** fire on routine ticks.
6. **DPI scaling:** Visually verified at **100%, 125%, 150%, and 200%** Windows display scaling with zero clipped text, overlapping controls, or blurry icons.
7. **Manual Narrator gate:** Record a real **Windows Narrator + Accessibility Insights** pass (similar to Phase 1.1) covering Explorer, Process Graph Canvas, Outline view, and modals before parity cutover.

---

## 11. Benchmarking Protocol & Target Budgets

Benchmarks run side-by-side on the **same Windows machine** (same methodology as `docs/phase1.1/PERFORMANCE_REPORT.md`: external PowerShell script walking process tree CPU delta, working set, private bytes, threads, and handles; release builds; non-elevated session).

### Scenarios

1. **Cold start:** Launch → first painted populated Explorer frame (median of 5 runs).
2. **Live Explorer + Live Process Graph (1,000 ms interval, 30 s window):** `explorer.exe` focused.
3. **High-rate live stress (500 ms interval, 30 s window):** `explorer.exe` focused.
4. **Paused idle (30 s window, untouched):** Verify `0` OS polls, `0` repaints/sec, minimal CPU.
5. **Interaction stress (`--mock` 1,000-row table & 120-node graph):** Measure p50/p95 frame times during continuous scrolling and pan/zoom.

### Target Budgets vs. Measured v0.1.2 Tauri Baseline

| Metric | Tauri v0.1.2 Baseline (1,000 ms) | Native `egui` Target Budget |
| --- | ---: | ---: |
| Process count | 7 (1 app + 6 WebView2) | **1** |
| Working set (live 1 s) | 494.9 MB | **≤ 70 MB** |
| Private bytes (live 1 s) | 237.1 MB | **≤ 45 MB** |
| CPU % (all 4 cores, live 1 s) | 4.30% | **≤ 1.5%** |
| Paused idle repaints/sec | N/A | **0 repaints/sec** |
| Paused idle CPU % | N/A | **≤ 0.1%** |
| Cold start to first painted table | Not recorded in Phase 1.1 | **≤ 400 ms** |
| Sampler median latency (~275 procs) | ~29.4 ms | **≤ 35 ms** (zero UI-thread stalls) |
| Frame time during scroll / pan / zoom | N/A | **< 16.6 ms p95** |

Results will be recorded in a dedicated benchmark report (`docs/benchmarks/native-egui-vs-tauri.md`) before cutover approval.

---

## 12. Migration Strategy, Coexistence & Cutover Gate

1. **Additive workspace addition:** Add `"crates/native"` to root `Cargo.toml` `members`. Do **not** modify `crates/windows` behavior or remove `crates/app` / `ui/`.
2. **Continuous green CI during migration:** Existing verification commands must remain green on every PR:
   - `cargo fmt --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
   - `ui/`: `npm run check && npm test && npm run build`
3. **Explicit Parity Cutover Gate:** Removing `crates/app` and `ui/` and renaming `processlens-native` → `processlens` happens **only** in a separate follow-up PR after:
   - Every checklist item in §7 (Parity Criteria) passes.
   - All §9 settings migration & cross-crate round-trip tests pass.
   - §10 keyboard-only walkthrough, DPI checks, and Windows Narrator pass are recorded.
   - §11 side-by-side benchmark report is published and reviewed.
   - Owner approves cutover.

---

## 13. Architectural Risks & Mitigations

| ID | Risk | Impact | Mitigation |
| --- | --- | --- | --- |
| **R1** | **Windows GPU / driver compatibility (`wgpu` DX12 vs WARP) & cold-start/memory overhead** | DX12 shader compilation/driver heap may push past `70 MB` WS or `400 ms` cold start on Intel N150; `wgpu` may also fail on VMs/RDP if hardware adapter passes enumeration but fails `create_device`. | Trim `wgpu` features (`default-features = false`, DX12 only — no Vulkan/GL/naga bloat). Implement **explicit** retry with `force_fallback_adapter` (WARP) when hardware device/surface creation fails. Measure cold start & WS on N150-class hardware in the first vertical slice. |
| **R2** | **`egui_extras::TableBuilder` + AccessKit gaps & live-region announcements** | `TableBuilder` does not emit UIA `Table`/`DataGrid`/`Row`/`ColumnHeader`/`aria-sort`/`aria-rowcount` out of the box, and `egui` lacks a built-in `Live::Polite` announcer. | **Approved Option 1 + Stop-and-Reassess Gate:** Prototype custom `accesskit::Node` integration (`Table`/`Row`/`Cell`/sort/row-count + `Live::Polite` status node) on top of `TableBuilder` in the first vertical slice and validate directly with Windows Narrator before building remaining views. If unreliable, stop and reassess rather than silently reducing Explorer accessibility. Keep `Outline` view as the primary structured screen-reader graph representation. |
| **R3** | **Visual polish drift toward default gray `egui`** | Native rewrite feels like a downgrade from v0.1.2’s React Flow aesthetic. | Build `theme.rs` + reusable card/pill/chip/badge primitives mapped 1:1 from `tokens.css` before building views. Compare side-by-side screenshots against `docs/graph-reactflow-app-dark.png` and `docs/graph-reactflow-app-light-theme.png`. |
| **R4** | **Font availability, variable font axes, & Unicode fallback** | `SegUIVar.ttf` variable axes don't render bold/semibold reliably in `egui`/`ab_glyph`; `CascadiaMono.ttf` is absent on stock Win10; default `egui` fonts lack CJK/international glyphs; multi-MB font reads slow cold start. | Load static `segoeui.ttf` + `segoeuib.ttf` / `seguisb.ttf` and `CascadiaMono.ttf` → `consola.ttf`; add lightweight lazy Unicode fallback font loading for non-Latin process names. Test on Win10 & Win11 fonts. |
| **R5** | **UI thread stalls from heavy Win32 enrichment calls** | Selecting a process with 1,000+ modules or clicking `Verify` freezes pan/zoom or scrolling. | All `quick_detail`, `build_roadmap`, and `verify_signature` calls execute exclusively on `"processlens-worker"` with pre-execution `AtomicU64` gen-token skipping. |
| **R6** | **Unintentional continuous repaint loops** | Hidden `request_repaint()` calls burn CPU while idle/paused. | Strict reactive repaint architecture (§8) + atomic repaint counter asserted at `0` during paused idle benchmark. |
| **R7** | **Native OS integration gaps without Tauri** | Missing window icon, wrong system theme/reduced-motion detection. | Embed existing `crates/app/icons/128x128.png` / `32x32.png` for window & logo; read `AppsUseLightTheme` and `SPI_GETCLIENTAREAANIMATION` directly via Win32. |
| **R8** | **Subtle behavioral drift from TypeScript stores** | Edge cases in tree orphan grouping, PID reuse, layout math, or `Escape` precedence diverge silently. | Port pure logic (`layout.ts`, `highlight.ts`, `processes.svelte.ts`, `roadmap.svelte.ts` helpers) into `crates/core` along with their existing unit tests (`layout.test.ts`, `highlight.test.ts`, `processes.test.ts`). |
| **R9** | **`egui` modal focus trapping, focus restore, & shortcut collisions** | No built-in `<dialog>` inertness/focus-return; `zoom_with_keyboard` (`Ctrl+=`/`-`/`0`) collides with graph shortcuts; `TextEdit` swallows `Escape`. | Explicitly disable `zoom_with_keyboard`; implement modal backdrop inertness, Tab trapping, focus-return handle for `Why?`, and top-level `Escape` interception in `eframe::App::update`. |
| **R10** | **Shared `Mutex<InspectorState>` contention & `last_snapshot` mismatch in `crates/windows`** | `sample_processes()` holds `self.state.lock()` for ~29–58 ms (up to 263.5 ms), serializing worker cache checks behind it; `quick_detail()` computes `parent_link` from `guard.last_snapshot` rather than the caller's `snapshot_rows`. | Document as known `crates/windows` behavior (doesn't stall UI thread since both run on background threads); if `parent_link` race appears in QA, compute `parent_link` in `crates/core` from the UI snapshot inside a future targeted fix without expanding handle rights. |
| **R11** | **Worker head-of-line blocking & window-close hang** | In-flight `WinVerifyTrust` or 1,200-module scan delays newer requests or blocks `on_exit` `join()`. | Worker checks `AtomicU64` latest-gen token *before starting* each queued job; `on_exit` signals cancel and waits with a short bounded timeout before detaching if an OS call is still blocked. |
| **R12** | **Windows clipboard error swallowing** | `egui`'s `ctx.copy_text()` ignores `OpenClipboard` failures, breaking `"Copied"` vs `"Could not copy <label>."` parity. | Call `arboard` or Win32 clipboard APIs directly and check the `Result` before updating UI feedback/announcement. |
| **R13** | **Custom dashed/dotted Bézier curves & hit testing** | `egui::Painter` lacks native dashed/dotted cubic Bézier strokes and retained SVG hit targets. | Flatten Béziers to polylines for `5 5` inferred dashes, `1.5 4` unavailable dots, animated hover `dashoffset`, and zoom-normalized curve-distance hit testing with node occlusion. |
| **R14** | **Concurrent `settings.json` replacement** | Fixed `.tmp` name + `remove_file` before `rename` risks missing-file windows or `ERROR_SHARING_VIOLATION` while Tauri and native coexist. | Use a unique temp filename (`settings.<pid>.<counter>.tmp`) + atomic `ReplaceFileW` / `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`. |
| **R15** | **Duplicate `windows` crate versions & headless CI** | `Cargo.lock` already carries `windows 0.62.2` and `0.101.0`; `windows-latest` CI has no hardware GPU; `ubuntu-latest` CI runs `cargo fmt --check` across the whole workspace. | Isolate Win32 helpers strictly inside `crates/native` using one consistent `windows` version (no mixing `HWND` types). Gate any GPU/window tests so headless CI stays green. |
| **R16** | **Unfocused OS theme switches** | Polling `AppsUseLightTheme` / `SPI_GETCLIENTAREAANIMATION` on startup and `focused` delta misses changes while unfocused. | Acceptable for Milestone 1; add a `WM_SETTINGCHANGE` subclass/listener only if live unfocused theme tracking is needed. |

---

## 14. Decisions Made & What Is Left to the Builder

### Decided (by Owner)

- Native rewrite engine: **`egui` (`eframe`)** with custom ProcessLens token layer.
- Milestone sequencing: **Native parity rewrite first** (standalone); **Restart app for Administrator + Kill process** second; **60-tick sparklines + Tree CPU** third.
- **Kill a module** is dropped.
- Preserve `crates/core` and `crates/windows`; move graph layout/highlighting into `crates/core`.
- Use new workspace crate (`crates/native`); keep Tauri (`crates/app` + `ui/`) intact and buildable until parity is validated.

### Minor Design Calls (made by Designer — flag if you disagree)

- **Wire `showExitedChildren` cleanly in `crates/core::roadmap_runtime::apply_tick_to_roadmap`:** In v0.1.2 the setting is persisted and shown in Settings but unused in `roadmap.svelte.ts`. When `false`, omit exited children + their `child_edges` (updating `total_children_count` & `summary_sentence` without promoting overflow or shifting surviving child slots), applied immediately when toggled.
- **Reconcile cached roadmap on Graph tab re-entry:** Preserve `RoadmapCache` (LRU cap `10`), apply live ticks to the active roadmap, and reconcile missed ticks when switching back to the Graph tab so returning from Explorer never shows stale exited nodes (enrichment caches still refresh only on explicit Refresh).
- **Canonical user-facing wording:** Keep `crates/core`'s detailed phrasing inside `evidence.note` / `edge.label` (preserving existing tests) and use `ui/src/lib/types.ts`'s concise wording (`"Not visible — access denied"`, `"start times unavailable"`, `"Not visible"`) for status chips and details labels.
- **Fix 3 clear v0.1.2 bugs instead of porting them:** (1) scope cached `SignatureInfo` per `ProcessKey` so `goBack()`/`jumpToBreadcrumb()` never show the wrong process's signature; (2) match parent jumps strictly by `ProcessKey` (never bare `pid`); (3) mask `image_path` in table row tooltips when `hide_sensitive_values` is on. Also flatten tree indentation to `0` when `QuickFilter != All`, standardize `build_pid_index` on `crates/core::tree::build_pid_index` (first-record-wins), use ASCII case-insensitive name sorting in dep-free `crates/core`, and suppress view/modal-stacking global shortcuts while an overlay is open.
- **Dynamic `DemoMockInspector` wrapper for `--mock`:** Leave static `crates/core::MockInspector` untouched and add a thin dynamic wrapper inside `crates/native` reproducing `ui/src/lib/mockData.ts`'s key scenarios (CPU/mem jitter, exits, overflow, PID reuse, 4-service `svchost.exe`, protected `MsMpEng.exe`, signature states) for QA/benchmarks.
- **Single-thread background worker (`"processlens-worker"`) with pre-execution `AtomicU64` gen-token skipping** instead of spawning ad-hoc threads per click.
- **Keep `crates/app` completely untouched for Milestone 1:** Validate settings cross-compatibility via a checked-in verbatim v0.1.2 `settings.json` fixture rather than adding a `lib.rs` to `crates/app`.
- **Binary name `processlens-native` during coexistence**, renamed to `processlens` only in the cutover PR.
- **`--diagnostics` / `--bench-exit-after` hooks** for reproducible idle-repaint and benchmark assertions.
- **Vector `Painter` icons** instead of embedding SVG rasterization crates (`resvg`/`usvg`), keeping compile times and binary size tiny while staying razor-sharp at 100%–200% DPI.

### Approved Owner Decisions (2026-12-30)

- **Accessibility (Option 1 — Prototype + Stop-and-Reassess Gate):** Prototype custom `accesskit::Node` integration on top of `egui_extras::TableBuilder` (plus a `Live::Polite` discrete announcer) in the first vertical slice and test directly with Windows Narrator before building the remaining views. Explicit accessibility acceptance criteria govern sign-off; if the prototype proves unreliable, stop and reassess rather than silently reducing Explorer accessibility.
- **Settings `Save`/`Cancel` (Option 1 — Intentional UX Improvement Over v0.1.2):** Implement consistent transactional `Save`/`Cancel`:
  - Visual settings (`theme`, `density`, `reduceMotion`, `hideSensitiveValues`) preview immediately, with `Cancel` restoring their previous values.
  - `Save` persists the complete settings transaction atomically.
  - `refreshIntervalMs` updates the running sampler immediately after `Save`.
  - `ancestorDepth` and `showExitedChildren` apply immediately after `Save`.
  - `startPaused` applies on next launch.
- **Design approved:** Full design approved as the basis for the staged Milestone 1 implementation plan.

### Left to the Builder (during Planning & Implementation)

- Exact minor versions of `eframe`, `egui`, `egui_extras`, and `image` (or minimal PNG decoder) pinned in `Cargo.lock` (must satisfy `MIT OR Apache-2.0`).
- Internal file/module split under `crates/native/src/views/`.
- Exact implementation of the `wgpu` DX12 + WARP adapter selection helper within `eframe::NativeOptions`.
- Exact PowerShell benchmark runner script layout under `scripts/` or `docs/benchmarks/`.
