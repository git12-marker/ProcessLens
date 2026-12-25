# ui/src/lib/stores

## Overview
Svelte 5 rune-based singleton stores managing live process snapshots and diffs, Process Graph state and navigation history, selected-process details and signature verification, and persisted UI settings.

## Interface
- `[processes.svelte.ts:SortColumn]`, `[processes.svelte.ts:SortDirection]`, `[processes.svelte.ts:DiffApplyResult]`, `[processes.svelte.ts:TableDisplayRow]` Exported types and interfaces.
- `[processes.svelte.ts:ORPHAN_GROUP_ID]` Exported constant `'__group:orphans__'`.
- `[processes.svelte.ts:applyDiffToMap]` Exported function `(map, diff) => DiffApplyResult`.
- `[processes.svelte.ts:isSeqGap]` Exported function `(prevSeq, nextSeq) => boolean`.
- `[processes.svelte.ts:processStore]` Exported singleton `ProcessStore` exposing reactive snapshot/filter/tree state, getter `count`, and methods `addTickListener`, `init`, `destroy`, `loadSnapshot`, `setInterval`, `togglePause`, `manualRefresh`, `toggleSort`, `toggleGroup`, `setTreeMode`, `getProcess`, `getFilteredRows`, `getDisplayRows`.
- `[roadmap.svelte.ts:RelationFilters]`, `[roadmap.svelte.ts:NodeSearchMatch]`, `[roadmap.svelte.ts:BreadcrumbEntry]`, `[roadmap.svelte.ts:SidePanelTab]` Exported types and interfaces.
- `[roadmap.svelte.ts:roadmapStore]` Exported singleton `RoadmapStore` exposing reactive graph/panel/history/Why? state and methods `open`, `recenter`, `goBack`, `jumpToBreadcrumb`, `refreshDetails`, `extendAncestors`, `toggleHub`, `expandHub`, `selectNode`, `clearSelection`, `setLayoutMode`, `openWhy`, `openWhyForSelected`, `closeWhy`, `getNodeById`, `getEdgeById`, `getSearchMatches`, `applyTick`.
- `[selection.svelte.ts:selectionStore]` Exported singleton `SelectionStore` exposing reactive selection/detail/signature/live-region state, getter `currentRecord`, and methods `announce`, `select`, `fetchDetail`, `checkSignature`, `handleProcessRemoved`, `syncPinnedSnapshot`, `clear`.
- `[settings.svelte.ts:settingsStore]` Exported singleton `SettingsStore` exposing reactive `value`, `resolvedTheme`, `loaded`, and methods `init`, `destroy`, `update`, `toggleHideSensitive`, `reset`, `maskSensitive`.

## Invariants
- `[processes.svelte.ts:applyDiffToMap]` Keys entries by `processKeyId(rec.key)`; skips `metricsUpdated` entries absent from `map` and updates only `cpuPercent`, `privateWorkingSetBytes`, `workingSetBytes`, and `threadCount`.
- `[processes.svelte.ts:isSeqGap]` Returns `true` iff `prevSeq > 0 && nextSeq !== prevSeq + 1`.
- `[processes.svelte.ts:ProcessStore.init]` Forces `intervalMs` to `null` when `startPaused` is `true` and sets `paused = startPaused || initialIntervalMs === null`.
- `[processes.svelte.ts:ProcessStore.handleTick]` Ignores ticks while paused and guards sequence-gap `getSnapshot()` resyncs with `resyncing` to prevent concurrent resync calls.
- `[processes.svelte.ts:ProcessStore.replaceSnapshot]` Replaces `byId` with a fresh `Map` and increments both `topologyVersion` and `metricsVersion`; overwrites `error` only when `snap.lastError` is truthy.
- `[processes.svelte.ts:ProcessStore.setTreeMode]` Switches `sortColumn` from `'cpu'` to `'startTime'` ascending when enabling tree mode.
- `[processes.svelte.ts:ProcessStore.toggleSort]` Defaults new columns to `'asc'` for `'name'`, `'pid'`, `'ppid'` and `'desc'` for `'cpu'`, `'memory'`, `'startTime'`.
- `[processes.svelte.ts:ProcessStore.compareRecords]` Sorts unavailable CPU/memory as `-1` and nullish `creationTimeMs` as `Number.MAX_SAFE_INTEGER`, breaking ties by `a.key.pid - b.key.pid`.
- `[processes.svelte.ts:ProcessStore.getDisplayRows]` In tree mode, routes missing parents, self-parents, and PID-reused parents (`pStart > cStart + 1000`) into `ORPHAN_GROUP_ID`; promotes children to roots when search filters out their parent; breaks cycles via a `visited` `Set`; clamps depth at `10`; tracks `topologyVersion` and `metricsVersion`.
- `[roadmap.svelte.ts:RoadmapStore.getOptions]` Clamps `ancestorDepth` to `[1, 32]`, caps default depth at `Math.min(3, settingsStore.value.ancestorDepth)` when `window.innerWidth < 1200` and no override is set, and fixes `maxChildren` to `8`. `extendAncestors` adds `3`, clamped to `32`.
- `[roadmap.svelte.ts:RoadmapStore.loadCurrent]` Uses monotonic `loadToken` to drop stale async `getRoadmap` responses.
- `[roadmap.svelte.ts:RoadmapStore.open]` Pushes `backStack` only when `pushHistory` is `true`, previous key/label exist, and focus changed; truncates `breadcrumb` on revisit; resets `ancestorDepthOverride`, `expandedHubs`, `searchQuery`, and `sidePanelTab`.
- `[roadmap.svelte.ts:RoadmapStore.getNodeById]` / `[roadmap.svelte.ts:RoadmapStore.getEdgeById]` Synthesize virtual `RoadmapNode`/`RoadmapEdge` objects for hubs and `overflow:${focus.id}`; map `hub.state === 'notVisible'` to edge state `'unavailable'`.
- `[roadmap.svelte.ts:RoadmapStore.getSearchMatches]` Caps case-insensitive matches at `40` and attaches `collapsedHubId` for collapsed hubs/overflow.
- `[roadmap.svelte.ts:RoadmapStore.applyTick]` No-ops when `model` is `null` or `'historical'`; transitions exited focus to `'historical'`, exited `'process'` ancestors to `'missingParent'` (`'inferred'`/`'parentExited'`), and exited alive children to `isAlive: false`.
- `[selection.svelte.ts:SelectionStore.currentRecord]` Prefers live `processStore.getProcess(selectedId)` and falls back to `pinnedRecord`.
- `[selection.svelte.ts:SelectionStore.select]` No-ops when already selected and alive; otherwise clears `exitedAtMs`, `signature`, and `signatureError` before calling `fetchDetail`.
- `[selection.svelte.ts:SelectionStore.fetchDetail]` / `[selection.svelte.ts:SelectionStore.checkSignature]` Guard async state writes against stale `requestToken` / changed `selectedId`. `handleProcessRemoved` sets `exitedAtMs` at most once; `syncPinnedSnapshot` updates only while alive.
- `[settings.svelte.ts:FALLBACK_SETTINGS]` Defaults: `dark`, `compact`, `reduceMotion: false`, `refreshIntervalMs: 1000`, `startPaused: false`, `ancestorDepth: 5`, `showExitedChildren: true`, `hideSensitiveValues: false`.
- `[settings.svelte.ts:SettingsStore.maskSensitive]` Masks `'user'` as `'[hidden user]'`, `'path'` as `…\\${file}`, and `'command'` as `'[hidden — Hide sensitive values is on]'` when enabled.
- `[settings.svelte.ts:SettingsStore.init]` Registers at most one `matchMedia` listener; `[settings.svelte.ts:SettingsStore.update]` merges optimistically and retains local values if `saveSettings` fails.

## Side Effects
- `[processes.svelte.ts:applyDiffToMap]` Mutates the passed `Map` in place via `delete` and `set`.
- `[processes.svelte.ts:ProcessStore]` Calls IPC `getSnapshot`, `subscribeTicks`, `setRefreshInterval`, and `triggerManualSample`; manages `onTickListeners` set and subscription teardown.
- `[roadmap.svelte.ts:RoadmapStore]` Calls IPC `getRoadmap`; reads `window.innerWidth` and `document.activeElement`; schedules focus restoration via `queueMicrotask`; invokes `selectionStore.select` and `selectionStore.announce`.
- `[selection.svelte.ts:SelectionStore]` Calls IPC `getProcessDetail` and `verifySignature`; triggers repeated screen-reader announcements via `queueMicrotask`.
- `[settings.svelte.ts:SettingsStore]` Calls IPC `getSettings`, `saveSettings`, and `resetSettings`; mutates `document.documentElement.dataset.{theme,density,reducedMotion}`; attaches/removes a `window.matchMedia('(prefers-color-scheme: dark)')` `'change'` listener.

## Verification
- Run: `npm test` (in `ui/`)
