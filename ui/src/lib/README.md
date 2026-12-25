# ui/src/lib

## Overview
Shared TypeScript domain types, formatting helpers, glossary definitions, Tauri IPC wrappers with standalone browser mock fallback, Process Graph layout/highlighting engine, and Svelte 5 reactive stores.

## Interface
- `[types.ts]` Mirror types for backend DTOs and core models (`UnavailableReason`, `Field<T>`, `ProcessKey`, `ProcessRecord`, `RemovedRow`, `MetricDelta`, `SnapshotDiff`, `Capabilities`, `MonitoringDto`, `SnapshotDto`, `TickDiffDto`, `ApiError`, `RelationState`, `InferenceReason`, `Evidence`, `ElevationLevel`, `FileMetadata`, `SignatureStatus`, `SignatureInfo`, `ParentLinkSummary`, `QuickDetail`, `ModuleEntry`, `NetworkEndpoint`, `ServiceEntry`, `HubPreviewItem`, `ResourceHub<T>`, `RoadmapOptions`, `RoadmapNode`, `RoadmapEdge`, `LaunchFacts`, `RoadmapModel`, `SettingsDto`, `WhyTarget`) plus pure helpers (`processKeyId`, `extractErrorMessage`, `formatBytes`, `formatCpu`, `formatTime`, `formatStartTime`, `formatDateTime`, `unavailableText`, `inferenceLabel`, `stateLabel`, `elevationLabel`, `signatureStatusLabel`, `formatBaseAddress`).
- `[ipc.ts]` `isTauriRuntime` plus wrappers for all 10 backend commands (`getSnapshot`, `subscribeTicks`, `setRefreshInterval`, `triggerManualSample`, `getProcessDetail`, `verifySignature`, `getRoadmap`, `getSettings`, `saveSettings`, `resetSettings`), falling back to `mockData.ts` outside Tauri.
- `[mockData.ts]` In-memory browser preview data and handlers (`DEFAULT_SETTINGS`, `mockGetSnapshot`, `mockNextTick`, `mockGetProcessDetail`, `mockVerifySignature`, `mockGetRoadmap`, `mockGetSettings`, `mockSaveSettings`, `mockResetSettings`).
- `[glossary.ts]` `GlossaryEntry` and `GLOSSARY_ENTRIES` (20 terminology definitions).
- `roadmap`: [./roadmap/README.md](./roadmap/README.md) - Pure graph layout (`layoutRoadmap`, `LAYOUT_CONSTANTS`) and directional highlight computation (`buildRelationshipGraph`, `resolveHighlightAnchor`, `computeRelationshipHighlight`).
- `stores`: [./stores/README.md](./stores/README.md) - Reactive singleton stores (`processStore`, `roadmapStore`, `selectionStore`, `settingsStore`).

## Invariants
- `[ipc.ts:isTauriRuntime]` Every IPC wrapper branches on `typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window` and falls back to `./mockData` outside Tauri.
- `[ipc.ts:subscribeTicks]` In mock mode, `intervalMs === null` returns a no-op cleanup without starting a timer; otherwise polls `mockNextTick()` at `intervalMs`. In Tauri mode, `intervalMs` is not sent to `invoke('subscribe_ticks', { channel })` and cleanup only replaces `channel.onmessage` with a no-op. `[ipc.ts:getRoadmap]` ignores `refresh` in mock mode. `[ipc.ts:setRefreshInterval]` sets `startPaused = intervalMs === null` in mock mode.
- `[types.ts:processKeyId]` Formats composite IDs as `${key.pid}:${key.creationTimeMs ?? 'unknown'}`, matching Rust `ProcessKey::id()`.
- `[types.ts:formatBytes]` / `[types.ts:formatCpu]` Return `'—'` for null, undefined, non-finite, or negative inputs; `formatCpu` formats `< 0.05` as `'0.0%'` and clamps `>= 100` to `'100%'`. `[types.ts:formatBaseAddress]` outputs `'0x'` + uppercase hex left-padded to at least 12 hex digits.
- `[mockData.ts:findRow]` Matches `(pid, creationTimeMs)` first, falling back to `pid`. `[mockData.ts:mockGetRoadmap]` halts ancestor traversal on cycle, missing parent, or PID reuse, partitions children at `options.maxChildren`, caps hub previews at `12`, and sets `modulesHub.state = 'notVisible'` for non-accessible focus rows.
- `[mockData.ts:mockNextTick]` Clamps updated metrics to `cpuPercent >= 0`, `workingSetBytes >= 128 * 1024`, and `privateWorkingSetBytes >= 64 * 1024`. `[mockData.ts:mockGetSettings]` / `mockSaveSettings` / `mockResetSettings` return shallow copies.
- `[mockData.ts:signatureFor]` / `[mockData.ts:mockVerifySignature]` `signatureFor` always sets `cacheOnly: true` and distinguishes `protectedProcess` for PID `3104`, while `mockVerifySignature` returns `accessDenied` for all `access === 'accessDenied'` rows.

## Side Effects
- `[ipc.ts]` Invokes Tauri IPC commands (`invoke`, `Channel<TickDiffDto>`) inside Tauri runtime; registers/clears `window.setInterval` in mock mode for `subscribeTicks`.
- `[mockData.ts]` Reads `Date.now()` at module load and per call; mutates module-level `mockSeq`, first 12 rows of `mockRows`, and `mockSettings`.
- `[types.ts:formatStartTime]` Reads current local wall-clock time via `new Date()`; time/date formatters depend on runtime locale.

## Verification
- Run: `npm test` (in `ui/`)
