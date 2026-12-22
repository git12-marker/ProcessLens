# Phase 1.1 — Implementation Report

Date: 2026-12-22
Scope: technical feasibility spike only. This is not the ProcessLens application.

## 1. Result in one paragraph

The spike was built and it runs on real Windows processes. A native Rust sampler
enumerates real processes with documented, read-only Windows APIs. A pure Rust
core keeps process identity as `PID + CreationTime`, computes snapshot diffs and
CPU deltas, and builds a parent-child relationship engine with explicit states
and evidence. A minimal Tauri 2 app sends ordered diff updates over a `Channel`
under a restrictive CSP with an empty capability permission list. A Svelte 5 +
TypeScript + Cytoscape.js window draws the real relationships and was exercised
live: select, highlight parent/children, collapse/expand branches, zoom,
recenter, resync, error propagation, and a real process start/stop cycle.
All required deliverables exist. Limitations and untested paths are listed in
`KNOWN_LIMITATIONS.md` and in each topic report.

## 2. What was implemented

Prototype root: `prototype/` (isolated from the future application).

| Workstream | Implementation | Main files |
| --- | --- | --- |
| A — native enumeration | `WindowsSampler::sample()`: Tool Help process list, then per PID `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, `GetProcessTimes`, `GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX2`, `QueryFullProcessImageNameW` | `prototype/windows/src/lib.rs` |
| A — identity | `ProcessKey { pid, creation_time_ms: Option<i64> }`, string id `pid:creation` or `pid:unknown`, `CpuTracker` keyed by the full key, diffs keyed by the full key | `prototype/core/src/model.rs` |
| A — availability | `Field<T> = Available(T) \| Unavailable(reason)`; reasons `accessDenied`, `processExited`, `awaitingNextSample`, `osError(n)`; never 0 or empty string for missing data | `prototype/core/src/model.rs` |
| B — relationship engine | `build_roadmap` and `build_snapshot_graph`; states `reported_by_windows`, `inferred`, `unavailable`; inference reasons `parent_exited`, `pid_reused`, `timestamps_too_close`, `timestamps_unavailable`; evidence object on every edge | `prototype/core/src/graph.rs` |
| B — fixtures | 8 JSON fixture files + 9 fixture tests covering simple chain, missing parent, PID reuse, close timestamps, inaccessible process, terminated process diff, PPID cycle, option caps | `prototype/core/tests/fixtures/*.json`, `prototype/core/tests/fixtures.rs` |
| C — Tauri backend | One sampler thread with `Condvar` wake-up; 6 read-only commands; `Channel<TickDiffDto>` with `seq` and `added/changed/removed`; typed `ApiError`; backend metrics | `prototype/src-tauri/src/main.rs` |
| C — security config | Strict CSP (not disabled), `withGlobalTauri: false`, no plugins, `bundle.active: false`, capability with `permissions: []` | `prototype/src-tauri/tauri.conf.json`, `prototype/src-tauri/capabilities/default.json` |
| D — roadmap UI | Svelte 5 runes + TypeScript + Cytoscape.js; deterministic preset layout computed in TypeScript; node selection with parent/child highlight; collapse/expand; zoom, fit, recenter; process picker with filter; details + evidence panel; pinned last model when the focus exits | `prototype/ui/src/**` |
| E — measurement | Standalone enumeration benchmark binary; backend metrics command; status bar shows per-tick payload/sample time/channel latency; external PowerShell measurement of app + WebView2 tree | `prototype/windows/src/bin/bench.rs`, `prototype/src-tauri/src/main.rs`, `prototype/ui/src/components/StatusBar.svelte` |
| Project files | `prototype/README.md`, workspace manifests, icons, Tauri config | `prototype/` |

## 3. Restrictions check

| Restriction | Status |
| --- | --- |
| Do not implement the complete application | Respected: read-only spike in `prototype/` only |
| No process termination functionality | Respected: the app has no write/terminate command or UI. Test harnesses (`cargo test`, `bench`) and the live test script killed only processes they started themselves |
| No administrator privileges by default | Respected: ran in a normal, non-elevated session; no manifest requiring elevation |
| No telemetry, cloud services, accounts | Respected: zero network code, zero analytics, no accounts |
| No undocumented Windows APIs as core dependencies | Respected: only Tool Help, `OpenProcess`, `GetProcessTimes`, `GetProcessMemoryInfo`, `QueryFullProcessImageNameW` |
| Do not silently modify Phase 0 or Phase 0.1 documents | Respected: no root `*.md` or `phase0.1/` file was changed |
| Do not modify unrelated repositories | Respected: only `prototype/` and `phase1.1/` were created/edited |
| Do not claim untested functionality works | Respected: each report separates verified, implemented-not-exercised, and unmeasured items |

## 4. Build and test results

Environment: Windows 11 Home 10.0.26300 x64, Intel N150 (4 cores / 4 logical),
7.75 GB RAM, WebView2 Runtime 159.0.4402.72, Rust 1.100.1, Node 26.14.0.

| Check | Result |
| --- | --- |
| `cargo test -p processlens-core` | 6 unit tests + 9 fixture tests passed |
| `cargo test -p processlens-windows` | 1 real-process integration test passed (enumerates, checks own identity/path/memory/CPU, spawns `ping`, checks reported child edge, kills own child and sees it disappear) |
| `npm test` (vitest, layout) | 5 tests passed |
| `npm run check` (svelte-check) | 0 errors, 0 warnings |
| `npm run build` (Vite) | built; JS bundle 517,988 bytes (167.6 kB gzip), CSS 5,639 bytes |
| `tauri build --no-bundle` (release) | built; `prototype/target/release/processlens-spike.exe`, 8,691,712 bytes |
| Live app session | launched; real processes shown; interactions verified (see `ROADMAP_PROTOTYPE_RESULTS.md`) |
| `bench.exe 60 40` | produced real timings (see `PERFORMANCE_REPORT.md`) |

Bugs found and fixed during the spike:

1. Core re-export of `RoadmapNode` pointed at the wrong module (compile error, fixed).
2. A PPID cycle could draw both an ancestor edge and a child edge between the
   same two processes. The child list now excludes PIDs already on the ancestor
   chain; fixture test `cycle_in_reported_ppids_is_stopped` covers it.
3. Collapsing a branch hid the collapsed node itself. Collapsed nodes now stay
   visible with a `▸ collapsed` marker and only descendants are hidden.
4. The details panel showed a duplicate FOCUS badge and offered "Make focus" on
   the focus node itself (fixed). The info banner was not cleared when the focus
   changed (fixed).
5. The roadmap was refetched and the Cytoscape graph rebuilt on every CPU/memory
   tick. Now the roadmap is refetched only when the displayed topology can
   change, and the Cytoscape graph is rebuilt only when its structural signature
   changes.
6. A new cap test showed the total node cap could be exceeded (63 nodes with a
   cap of 60) because children were still added after the cap was reached. The
   child loop now stops at the cap; nodes never exceed `max_total_nodes`.

Build/tooling notes:

- `tauri-build` requires a Windows icon file; a placeholder icon was generated
  in `src-tauri/icons/` with `tauri icon` (it is not a product icon).
- The first release build exceeded a single command time budget and had to be
  run in the background; this is a tooling limit, not a build failure.
- `tauri build` hooks (`beforeBuildCommand`) were omitted from `tauri.conf.json`
  because the UI lives in a sibling folder; `npm run build` is run first and
  `tauri build --no-bundle` embeds `ui/dist`.

## 5. Not implemented (by scope or design)

- Process termination/suspension/priority or any write access.
- Modules, services, handles, network endpoints, command line, signatures,
  parent-process creation attribution beyond the reported PPID.
- History/persistence. The app only knows snapshots observed since it started.
- Per-core CPU or GPU, disk or network counters.
- Installer/bundle (`bundle.active: false`), updater, tray, settings, multiple
  windows.
- Mock/demo relationship types: the UI uses only real Windows data. Mock
  fixtures exist only in core tests and are clearly test data.

## 6. Deviations from the Phase 0.1 plan

- Added two diagnostic read-only commands, `ping` and `get_metrics`, to measure
  IPC round-trip and backend performance. They do not add capabilities.
- `RelationState::Unavailable` exists in the model and has an edge style, but
  the current rules never emit it. Everything the engine can see is either
  reported or inferred; "unavailable" remains reserved for future rule inputs.
- `ProcessKey.creation_time_ms` is optional (`None` = unknown due to access
  denied). The Phase 0.1 wording "PID + CreationTime" is kept; the unknown case
  is explicit and never faked as a timestamp.
- Roadmap options (`RoadmapOptions`) are sent from the frontend on every
  `get_roadmap` call; the backend sanitizes them (`ancestorDepth` 1–8,
  `maxChildren` 1–24, `maxGrandchildrenPerChild` 0–12, `maxTotalNodes` 4–120).
