# ui/src/components

## Overview
Svelte 5 UI components for ProcessLens: top navigation bar, status bar, Explorer split-pane table/details views, interactive HTML+SVG Process Graph canvas, inspector panel, accessible outline view, evidence (`Why?`) panel, settings/shortcuts modals, glossary drawer, and icon set.

## Interface
- `[TopBar.svelte:Props]` Navigation tabs (`explorer`/`roadmap`), theme toggle, glossary/shortcuts/settings launchers; `nav` landmark `'Workspace views'` with `aria-current="page"`.
- `[StatusBar.svelte:Props]` Live process count, monitoring rate, read-only privilege indicator, hide-sensitive toggle (`aria-pressed`), and version imported from `ui/package.json` (`0.1.2`).
- `[ExplorerView.svelte]` Exports type `QuickFilter` (`'all' | 'active' | 'accessible' | 'restricted'`) and method `focusSearch()`; split-pane container with search, quick filter chips, refresh interval select, pause/refresh controls, and keyboard/pointer `role="separator"` resizer.
- `[ExplorerDetails.svelte:Props]` Selected process details pane (`aside` `'Selected process details'`), exited status banner (`role="status"`), sensitive-value masking/toggle, parent navigation link, and signature verification button.
- `[ProcessTable.svelte:Props]` Virtualized ARIA `role="grid"` (`'Running processes'`) with sortable columns (`name`, `pid`, `ppid`, `cpu`, `memory`, `startTime`), tree/group toggles, and keyboard navigation (`ArrowUp`/`ArrowDown`/`Enter`/`Ctrl+Enter`).
- `[ProcessGraphView.svelte]` Exports `focusSearch()`; hosts graph header, breadcrumb `'Focus trail'`, node search popover (`role="listbox"`), layer/layout/mode toggle groups, split-resizer, `ProcessGraphCanvas`, `ProcessGraphOutline`, and `ProcessGraphInspector`.
- `[ProcessGraphCanvas.svelte:Props]` Interactive pan/zoom viewport (`role="application"`) rendering SVG cubic Bézier edges, HTML node cards (`focus`, `ancestor`, `child`, `ghost`, `overflow`, `hub`, `hubItem`), selected-node toolbar, minimap, view controls, context menu, hint banner, and legend. Keyboard contract: `Escape`, arrow navigation through `layout.navOrder`, `+`/`=`, `-`, `0`, `r`/`R`, `Enter`.
- `[ProcessGraphInspector.svelte:Props]` Virtualized tabbed inspector (`Details`, `Children`, `Modules`, `Network`, `Services`) with filter input, path copy button, signature check trigger, and `Why?` launchers.
- `[ProcessGraphOutline.svelte:Props]` Accessible `role="region"` outline of focus, origin, children, resource hubs, and limits with filter-restore and ancestor-extend actions.
- `[WhyPanel.svelte:Props]` Inline or modal (`role="dialog"`, `aria-modal="true"`) evidence card with expandable technical detail block.
- `[SettingsModal.svelte:Props]`, `[GlossaryDrawer.svelte:Props]`, `[ShortcutsModal.svelte:Props]` Modal/drawer dialogs closing on backdrop click or `Escape`.
- `[Icon.svelte]` Exported `IconName` union (40 icons); renders `aria-hidden="true"` inline SVG.

## Invariants
- `[ExplorerView.svelte:visibleRows]` / `[ExplorerView.svelte:detailWidth]` Quick filters drop group rows and disable tree mode (`treeMode && quickFilter === 'all'`). Details pane width defaults to `364px` and clamps to `[300, 480]px`.
- `[ExplorerDetails.svelte:onVerifySignature]` / `[ExplorerDetails.svelte:hideSensitive]` Verify button appears only when `!signature` and disables when loading or inaccessible. Path/command copy buttons hide when `hideSensitive` is `true`; displayed values pass through `maskSensitive`.
- `[ProcessTable.svelte:OVERSCAN]` Virtualizes rows with `OVERSCAN = 8`, default `rowHeight = 28` (updated from `--row-height` when `>= 24`), `privateWorkingSetBytes` falling back to `workingSetBytes`, and CPU bar clamped to `[0, 1]` when `> 0.05`.
- `[ProcessGraphCanvas.svelte:MIN_ZOOM]` Zoom clamps to `[0.35, 1.85]`; `fitView` caps at `1.04`; `centerFocus` clamps to `[0.85, 1.05]`. When `locked` is `true`, pan/wheel/zoom buttons/keys disable while `fitView`, `centerFocus`, minimap drag, and click-to-clear remain active.
- `[ProcessGraphCanvas.svelte:prefersReducedMotion]` Skips the 200ms ease-out transition when `settingsStore.value.reduceMotion`, `dataset.reducedMotion === 'true'`, or `(prefers-reduced-motion: reduce)` matches.
- `[ProcessGraphCanvas.svelte:relationshipHighlight]` Uses `resolveHighlightAnchor` over visible layout nodes/edges; excludes `searchMatchIds` from dimming. Context menu clamps assuming `212x156`; toolbar hides while panning and flips below when `topAbove < 42`; background click clears highlight only within `<= 4px` drag distance.
- `[ProcessGraphView.svelte:inspectorWidth]` Defaults to `380px` and clamps to `[300, 520]px`; displays loading/error cards only when `!model`.
- `[ProcessGraphInspector.svelte:ROW_H]` Virtualizes at fixed `ROW_H = 44`; merges `children` and `overflowChildren`; shows lock state card when hub state is `'notVisible'`; omits copy buttons when `hideSensitive` is `true`.
- `[ProcessGraphOutline.svelte:filters]` Hidden categories suppress list/Why controls and show filter-restore buttons; Focus buttons require non-null `key` (and `kind === 'process'` for ancestors).
- `[SettingsModal.svelte:draft]` Clamps `ancestorDepth` to `3..=10`; applies `theme`, `density`, `reduceMotion`, and `hideSensitiveValues` immediately via `onSave`, while deferring `refreshIntervalMs`, `startPaused`, `showExitedChildren`, and `ancestorDepth` until Save. Incoming `settings` prop updates merge only changed fields into `draft`, preserving unsaved deferred edits.
- `[TopBar.svelte:nav-tab]` Disables Process Graph tab when `!roadmapLabel`. `[StatusBar.svelte:rateText]` Always labels session as read-only.

## Side Effects
- `[ExplorerView.svelte:imports]` No component invokes Tauri IPC directly; mutations flow through `$props()` callbacks (only `ProcessGraphCanvas.svelte` reads `processStore.metricsVersion`/`getProcess` and `settingsStore.value.reduceMotion` directly).
- `[ExplorerDetails.svelte:copyValue]` / `[ProcessGraphInspector.svelte:copyValue]` Write raw text to `navigator.clipboard.writeText`, call `onAnnounce`, and start an untracked 1600ms `window.setTimeout` to clear `copiedField`.
- `[ExplorerView.svelte:startResize]` / `[ProcessGraphView.svelte:startResize]` Attach window `pointermove`/`pointerup` listeners during split-pane drag (removed on `pointerup`).
- `[ProcessTable.svelte:$effect]` / `[ProcessGraphCanvas.svelte:ResizeObserver]` / `[ProcessGraphInspector.svelte:$effect]` Attach `ResizeObserver` (and `MutationObserver` on `data-density` in `ProcessTable.svelte`), disconnecting on cleanup; `ProcessGraphCanvas.svelte` also calls `setPointerCapture`/`releasePointerCapture`, `requestAnimationFrame`/`cancelAnimationFrame`, `window.matchMedia`, and `e.preventDefault()` on wheel/contextmenu events.
- `[WhyPanel.svelte:$effect]` Focuses `closeBtn` when `modal` is `true`; `[ProcessGraphView.svelte:focusSearch]` and `[ExplorerView.svelte:focusSearch]` focus/select search inputs.

## Verification
- Run: `npm run check` and `npm test` (in `ui/`)
