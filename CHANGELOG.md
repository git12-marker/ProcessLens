# Changelog

All notable changes to ProcessLens are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0-alpha.1] - 2027-01-02

First alpha preview of ProcessLens `v0.2.0`, introducing five session-only, in-memory analysis and readability features while preserving strictly read-only, offline operation and zero disk history.

### Added

- **Snapshot Comparison (`Compare` tab)**: capture immutable in-memory process snapshots (plus an automatic `Launch` baseline), rename/delete/swap snapshots, clear unpinned slots, and compare any two moments (or baseline vs. `Live`) using `diff_rows`. Uses signed `i128` memory deltas and signed CPU deltas, preserves simultaneous change flags (`Added`, `Removed`, `PID reused`, `Topology`, `Metrics`), keeps **Private WS** and **Working Set** strictly separate, pairs verified PID reuse without subtracting distinct lifetimes, and enforces `MAX_SNAPSHOTS = 8` and `MAX_TOTAL_SNAPSHOT_RECORDS = 4_000`.
- **Graph Readability LOD**: adds zoom-aware `Full` (`>= 0.72`), `Compact` (`0.46..0.72`), and `Overview` (`< 0.46`) rendering inside Process Graph cards without altering layout coordinates, hit-testing, edges, or minimap behavior, paired with unscaled (`1.0x`) hover callout tooltips that keep `PWS` vs. `WS` bases explicit and mask sensitive paths.
- **Process History (`History` tab)**: bounded session-only ring buffer (`MAX_HISTORY_EVENTS = 1_000`) tracking observed appearances, exits (preserving last-observed metrics), topology changes, and same-tick / cross-tick PID reuse with startup baseline suppression. Separates background recording from pausing the displayed feed (`Pause feed` / `Resume feed` with `+N new` indicator), labels timestamps explicitly as polling-tick **observation times**, masks sensitive paths in search, supports opening live processes in Graph, and pins exited processes cleanly in Explorer Details via **Inspect last observed**.
- **CPU & Memory Sparklines (Explorer Details)**: bounded session-only `MetricSeriesStore` (`60` samples per process, `MAX_LIVE_SERIES = 1_024`, `MAX_EXITED_SERIES = 128`, FIFO eviction with active-selection protection). Records samples even when metrics are unchanged, separates distinct lifetimes, renders unavailable values as explicit gaps, keeps **Private WS** and **Working Set** explicitly labeled and never mixed, shows **`Collecting…`** until two samples exist, displays actual elapsed wall-clock time, current value, and peak, and provides passive hover tooltips with zero background timers or extra repaints.
- **Explorer Tree Totals**: iterative, cycle-safe `O(N)` post-order spanning-forest rollups cached once per snapshot or filter/toggle change (`reproject_rows`). Shows a subtle `Σ` pill beside parent rows in Tree mode (with individual CPU/Memory values preserved), marks incomplete totals with `*` and concise unavailable-only labels (`Σ N · unavailable` / `Σ N*`), keeps **Private WS** and **Working Set** totals strictly separate in tooltips, labels search-filtered results as **visible-family subtotals**, and adds a **`Σ Tree totals`** toggle inside the Tree-mode strip while leaving flat mode unchanged.

### Changed

- Updated workspace, in-app version strings, `README.md`, `crates/core/src/README.md`, and `docs/KNOWN_LIMITATIONS.md` to `0.2.0-alpha.1`.

## [0.1.3] - 2027-01-01

First stable release of the standalone native Rust (`egui` / `eframe` / `wgpu` DirectX 12) desktop application, consolidating all `v0.1.3-beta` through `v0.1.3-beta.3` features with stability and reliability hardening. ProcessLens remains strictly read-only and offline; Snapshot Comparison stays on the `v0.2.0` roadmap.

### Fixed

- **Windows 10 `< 19041` memory counter fallback**: fall back from `PROCESS_MEMORY_COUNTERS_EX2` to `PROCESS_MEMORY_COUNTERS_EX` on `ERROR_INVALID_PARAMETER` / `ERROR_BAD_LENGTH`, keeping Working Set and Commit populated while reporting Private Working Set explicitly as `Not supported on this system` instead of `ProcessExited`.
- **`WindowsInspector` lock split and PID-reuse guards**: move the baseline sampler lock out of shared inspector state so sampling does not hold state across Win32 enumeration, and re-verify process identity after collecting modules, network endpoints, and services.
- **Bounded extended-monitoring state**: cap cached signature states at `512` (retaining active selection), prune exited process IDs from Explorer collapsed groups (preserving `ORPHAN_GROUP_ID`), and cap graph breadcrumb/back-stack history at `64` entries.
- **Per-field settings recovery**: recover invalid, missing, mistyped, unknown-enum, or out-of-range fields in `settings.json` individually to defaults without discarding valid sibling preferences or modifying the file on disk.
- **High-DPI window sizing and font resolution**: clamp initial and minimum window sizes to the logical primary work area at high display scaling, and resolve system fonts via `%SystemRoot%\Fonts` / `%WINDIR%\Fonts`.
- **Diagnostic timed exit when minimized or occluded**: evaluate `--bench-exit-after` in `eframe::App::logic` and request a wake repaint after queuing `ViewportCommand::Close` so minimized, hidden, or paused diagnostic runs exit on time.

### Added

- **Settings save-failure indicator**: surface a `"Settings not saved"` status-bar badge with the error details in a hover tooltip whenever persisting `settings.json` fails.
- **`--warp` diagnostic flag**: force the DX12 software WARP adapter explicitly from the CLI for fallback testing and diagnostics.

### Changed

- **Release metadata & documentation**: updated workspace, in-app version strings, `README.md`, and `docs/KNOWN_LIMITATIONS.md` from `0.1.3-beta.3` to `0.1.3`.

## [0.1.3-beta.3] - 2026-12-31

### Added

- **Persistent graph preferences**: persist `layoutMode`, `viewMode`, `showMinimap`, `inspectorOpen`, `inspectorWidthPx` (`300..=520`), and `hintDismissed` under `settings.graph` while omitting defaults on serialization for backwards compatibility with older `settings.json` files; defer writes during Inspector splitter drag and restore cleanly on Settings reset/cancel.
- **Search popover keyboard navigation**: navigate Process Graph search matches with `ArrowUp`/`ArrowDown` (auto-scrolling the active row into view) and reveal the active match with `Enter`, keeping focus locked inside the input (including on zero-match queries) while preserving horizontal cursor movement and capping displayed results at 40 with a truncation notice.
- **Inspector tab keyboard navigation**: switch Inspector tabs with `ArrowLeft`/`ArrowRight` (wrapping), `Home` (**Details**), and `End` (**Services**) using native `egui` focus-lock filtering and AccessKit focus actions without conflicting with canvas navigation.
- **Expanded-hub readability**: show concise truncation subtitles (`12 of N · Inspector`) on expanded hubs exceeding the 12-item preview cap and unscaled hover tooltips for `HubItem` cards (masking module paths when **Hide sensitive values** is enabled).
- **Current known limitations log**: added `docs/KNOWN_LIMITATIONS.md` describing the native Rust `v0.1.3-beta.3` app.

### Changed

- **Search highlighting across views**: match hub labels (`modules`, `network endpoints`, `services`) alongside items; dim non-matching cards/edges during active search while keeping a dedicated highlight ring on matching focus/selected nodes, highlighting matches on the minimap, and highlighting Outline rows without hiding structure.
- **Inspector reveal continuity**: clicking a `HubItem` or revealing a search match (including remote network endpoints with addresses and ports) selects the owning hub/overflow node, focuses the corresponding Inspector tab with its filter pre-filled, and queues off-screen centering; revealing an overflow child never inserts `overflow:*` into `expanded_hubs`, and falling back from an overflow node with zero children resets the tab to **Details**.
- **Clear `Standard`-mode Hub → Column-1 edge routing**: route `Standard`-mode edges from expanded hubs to Column-1 `HubItem` cards through left/right gutters and horizontal row corridors so connectors do not cross Column-0 cards.
- **Documentation & metadata**: updated `README.md`, in-app shortcuts sheet, `crates/core/src/README.md`, obsolete legacy comments across `crates/`, and workspace/in-app version strings to `0.1.3-beta.3`.

## [0.1.3-beta.2] - 2026-12-31

### Fixed

- **Fit Graph for large layouts**: allow fitting below the interactive minimum zoom (`0.35`, down to `0.04`) so full 32-ancestor and expanded-hub graphs fit in minimum-size windows with the Inspector open; keep pointer hit-testing, edge tolerances, and minimap viewport tracking accurate at low zoom; fix zoom-out ratcheting after zooming in from a fitted view.
- **Reversible Settings reset**: stage default settings in the draft preview instead of immediately deleting `settings.json`, so **Cancel** restores original settings and **Save** persists defaults.
- **Process Graph selection persistence**: retain the selected node across same-focus refreshes when it still exists (falling back to the focus process if removed) while resetting selection when navigating to another process.
- **Immediate monitoring resume**: trigger an immediate sample when resuming paused monitoring (including with long polling intervals), cancel queued automatic resume samples when paused again, preserve explicit manual refreshes while paused, and avoid unnecessary samples when changing polling intervals while active.
- **Iterative Explorer tree traversal**: replace recursive tree traversal with an explicit stack to prevent stack overflows on deep process chains and cycles.

### Changed

- Updated `README.md`, `CONTRIBUTING.md`, and crate documentation for the native Rust workspace (`fda80a8`, `cea56ba`, `ddba634`).
- Updated workspace version metadata and in-app version strings to `0.1.3-beta.2`.

## [0.1.3-beta] - 2026-12-31

### Changed

- Replaced the legacy Tauri/WebView2 + Svelte desktop shell with the standalone native Rust (`egui` / `eframe` / `wgpu` DX12) engine (`crates/native`).
- Hardened Windows PE version metadata parsing in `crates/windows` with strict-provenance bounds checking and regression tests.
- Moved the legacy Tauri/Svelte implementation out of the main workspace and updated workspace CI and version metadata to `0.1.3-beta`.

## [0.1.2] - 2026-12-25

### Added

- Process Graph relationship highlighting: hover or select a card to highlight its visible ancestors, descendants, and connecting edges while unrelated cards and edges stay readable but dimmed. Press Escape or click the canvas background to clear the highlight.

### Changed

- Highlighted relationship paths use the blue accent and keep the reported, inferred, and unavailable edge styles. Clearing or moving the highlight transitions smoothly and respects reduced-motion settings.
- Replaced the top-bar brand mark with the new ProcessLens logo.
- Version metadata and in-app version strings updated to 0.1.2.

## [0.1.1] - 2026-12-24

### Changed

- Restyled the Process Graph canvas after the React Flow site for both dark and light themes: near-black and white surfaces, rounded cards with mono header strips, round connection handles, a dual dot grid, and gray edges.
- Switched the graph accent from pink to blue shades. Focus, selection, hover, the active header tab, primary toolbar buttons, and minimap focus use blue.
- Edge states stay gray by default. Hovered edges show a blue animated dash. Selected edges are light gray.
- Removed the edge glow and animated packet effects.
- Cleaned up graph CSS rules and declarations that the new theme replaces.
- Extended the graph theme to the whole app. The top bar, Explorer toolbar, process table, details pane, graph inspector, Outline cards, settings and shortcuts dialogs, glossary drawer, why panel, and status bar now share the dark/light surfaces, blue accent, pill controls, and mono labels.
- Moved the theme colours into `tokens.css`, so every view uses the same palette.
- Fixed Outline cards that could shrink and clip their rows inside the list.

### Added

- Overview map (minimap) in the corner of the graph. Click or drag it to move the view.
- Vertical graph controls for zoom in, zoom out, reset to 100%, fit graph, center on focus, lock pan and zoom, and show or hide the overview map.
- Selected-card toolbar with Focus, Expand or Collapse, and Why actions.
- Right-click context menu on cards with Make focus, Expand items or Collapse items, Center in view, and Why is this here?.
- Hover label pill on edges that shows the edge label or state.
- `0` keyboard shortcut to fit the graph in view.
- Graph screenshots in `docs/` for the dark and light themes.

## [0.1.0]

### Added

- Read-only Windows process explorer with a live sortable process table, search, tree view, pause and refresh, monitoring interval, and sensitive-value hiding.
- Process Graph with reported ancestry, children, modules, network endpoints, and services as hub nodes, plus a side inspector and an accessible Outline view.
- Why? evidence panels for relationships, with source, observation time, and limits.
- Offline embedded signature checks, local settings, light, dark, and system themes, and a built-in glossary.
- Tauri 2 desktop app with a strict CSP, no network requests, no telemetry, and no background updater.
