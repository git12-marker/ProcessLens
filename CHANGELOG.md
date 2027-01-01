# Changelog

All notable changes to ProcessLens are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
