# Phase 1.1 — Final Report

Phase 1.1 technical feasibility spike for ProcessLens. Date: 2026-12-22.
Prototype source: `prototype/`. Reports: this directory (`phase1.1/`).

## 1. Verdict

**The architecture is ready for full Phase 1 development, with conditions.**

All six objectives were demonstrated on real Windows processes: native
enumeration, reliable basic data with explicit unavailable states, PID-reuse-safe
identity (`PID + CreationTime`), Rust-to-frontend typed communication, efficient
live diff updates over an ordered Tauri `Channel`, and an interactive roadmap
on real parent-child data. Nothing in the required scope failed permanently.

Conditions before Phase 1:

1. Replace the per-tick full process-list re-render with a topology/value split
   or virtualization; WebView2 dominates the measured CPU and memory.
2. Decide the identity semantics for processes without a creation time
   (`pid:unknown`) and whether the `unavailable` relationship state is kept.
3. Add automated end-to-end tests (command layer, gap → resync, PID reuse) and
   a soak test; the spike's live verification was manual.
4. Keep non-elevated operation as the default: about half of the processes are
   access denied and the product must present partial data honestly.

## 2. What was successfully implemented

- **Workstream A**: `prototype/windows` native sampler using only documented,
  read-only APIs (Tool Help, `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`,
  `GetProcessTimes`, `GetProcessMemoryInfo` EX2, `QueryFullProcessImageNameW`).
  Collects name, PID, PPID, path, creation time, memory, CPU and access
  status. Access-denied and exited-during-enumeration processes are handled per
  process. Unavailable values carry a reason and are never faked as 0 or empty.
- **Identity**: `ProcessKey { pid, creation_time_ms }` everywhere (maps, diffs,
  CPU tracker, graph edges, UI ids). A reused PID is one removed key plus one
  added key, never a change, and never a parent edge to the newer process.
- **Workstream B**: pure Rust relationship engine with states
  `reported_by_windows` / `inferred` / `unavailable`, reasons `parent_exited`,
  `pid_reused`, `timestamps_too_close`, `timestamps_unavailable`, and an
  evidence object (source, observed time, plain-language note) on every edge.
  The note on reported links states that the reported PPID does not prove the
  creator. Fixtures and tests cover PID reuse, missing parents, terminated
  processes, inaccessible processes, close timestamps and PPID cycles.
- **Workstream C**: minimal Tauri 2 app with 6 read-only commands, typed DTOs
  on both sides, typed `ApiError`, one sampler thread, ordered
  `Channel<TickDiffDto>` diffs (`seq`, added/changed/removed, payload bytes),
  snapshot pull at startup/resync, strict CSP (not disabled),
  `withGlobalTauri: false`, no plugins, `capabilities` with `permissions: []`.
- **Workstream D**: Svelte 5 + TypeScript + Cytoscape.js roadmap on real data:
  click node (select + highlight parent and children + dim others), recenter,
  zoom, fit, pan/zoom enabled, expand/collapse branches, details panel,
  evidence panel, process picker, live status bar, visual distinction by
  relationship state, ghost placeholders, pinned last model on focus exit. Only
  parent-child links exist; no module or resource edges were invented.
- **Workstream E**: real measurements (below), documented hardware and
  methodology; standalone benchmark binary; backend metrics; status bar
  latency/sample/payload readouts; external measurement script.
- **Deliverables**: all 10 documents in `phase1.1/`, plus the isolated
  prototype with source, fixtures, tests, config and `prototype/README.md`.

## 3. What was tested

| Check | Result |
| --- | --- |
| `cargo test -p processlens-core` | 6 unit + 9 fixture tests passed |
| `cargo test -p processlens-windows` | 1 real-process integration test passed |
| `npm test` (vitest) | 5 layout tests passed |
| `npm run check` (svelte-check) | 0 errors, 0 warnings |
| `npm run build` | OK (JS 518 kB / 167.6 kB gzip) |
| `tauri build --no-bundle` | OK (release exe 8,691,712 bytes) |
| `bench.exe 60 40` | real enumeration timings captured |
| Live app, real input | real processes (274–286); node select/highlight; collapse/expand; zoom; recenter; picker filter + focus change; spawned `ping` appears, focusable with ghost parent and inferred conhost child; kill → removed + pinned last model; Pause/Resume; interval 1000↔250 ms; Ping RTT; manual Resync; Test error propagation (`focus_not_found`); child exit updates roadmap |
| External overhead measurement | app + WebView2 tree measured for 30 s at 1000 ms and 250 ms |

## 4. What failed, and what is not verified

**No required feature failed.** Bugs found and fixed during the spike:

- core re-export compile error (fixed);
- a PPID cycle could draw a duplicate ancestor/child edge (fixed + test);
- collapsing hid the collapsed node itself (fixed: node stays visible, only
  descendants hidden);
- duplicate FOCUS badge, "Make focus" shown on the focus node, stale info
  banner on focus change (fixed);
- unnecessary roadmap refetch/rebuild on every CPU/memory tick (optimized);
- total node cap could be exceeded (63 with a cap of 60) — found by a new test
  and fixed.

**Implemented but not exercised** (see `KNOWN_LIMITATIONS.md`):
`invalid_interval` UI path, sequence-gap → automatic resync (manual resync was
verified; 0 gaps observed), channel send failure, backend sample error display,
wheel zoom and drag pan gestures, background-click clear, "Make focus" button,
single-branch collapse via the details button on the final build, Vite dev
mode, live access-denied details panel, live PID reuse, `unavailable` edge
state (never emitted), live display caps (covered by a unit test).

**Explicitly out of scope**: termination/write operations, elevation,
modules/services/network/command line/signature, history/persistence,
installer, telemetry, cloud, accounts.

## 5. Actual performance measurements

Machine: Windows 11 Home 10.0.26300 x64, Intel N150 4C/4T, 7.75 GB RAM,
WebView2 159.0.4402.72, release builds, non-elevated session with background
apps running. Details and raw values: `PERFORMANCE_REPORT.md`.

| Measurement | Result |
| --- | --- |
| Sampler only, 274 processes, 40 runs | median 29.4 ms, p95 48.6 ms, min 19.3, max 54.0 |
| Sampler only, 334 processes (+60 idle `ping`), 40 runs | median 36.7 ms, p95 58.4 ms, min 24.1, max 263.5 (one outlier) |
| Accessible / denied / exited during enumeration | 138 / 135 / 1 (baseline); 198 / 135 / 1 (334 processes) |
| Live app at 1000 ms: Rust process | 0.74 % of all cores (≈3.0 % of one core), 30.0 MB WS, 5.8 MB private |
| Live app at 1000 ms: + 6 WebView2 children = tree | 4.30 % of all cores, 494.9 MB WS, 237.1 MB private |
| Live app at 250 ms: Rust process | 2.26 % of all cores (≈9.0 % of one core), 28.4 MB WS |
| Live app at 250 ms: tree | 8.21 % of all cores, 489.4 MB WS, 274.4 MB private |
| Full snapshot / first diff | 108.0 KB |
| Steady-state diff payload | 7.1–24.9 KB (typical ~10 KB), 17–49 changed rows per tick |
| Channel → UI latency | 2–11 ms at 1000 ms; 2–6 ms typical at 250 ms with one 89 ms sample |
| Ping round trip | 13.20 ms, then 8.30 ms |
| Roadmap build (backend) | 156–289 µs |
| Channel send errors / seq gaps | 0 / 0 |
| Rendering effect of roadmap rebuild skip | tree CPU −0.04 pt at 1000 ms (noise), −0.53 pt at 250 ms; not the expected big win |

Not measured: startup time, long-duration soak, other hardware/Windows 10,
process-count scalability beyond 334, frontend frame timings, profiler-isolated
cause of WebView2 CPU.

## 6. Windows API reliability findings

- Tool Help is reliable and cheap; per-process opening and queries dominate
  sample time (~0.12 ms per extra process).
- In a non-elevated session ~49 % of processes (135/274) were access denied.
  Partial data with explicit `unavailable(accessDenied)` is the normal case,
  not an exception.
- Exited processes between the snapshot and the query (code 87 / "exited during
  enumeration") occur in every sample; per-process handling prevents failures.
- Reported PPIDs often point to already-exited processes: live examples were
  `explorer.exe` → PID 6680 and `PING.EXE` → PID 17388. Ghost parents are
  essential.
- Close creation times are real: `conhost.exe` under `PING.EXE` was 21 ms newer,
  correctly classified inferred.
- CPU needs two samples per process; the first value is `awaitingNextSample`.
- No undocumented API, no write access, no elevation was used.

## 7. Tauri communication findings

- The ordered `Channel` diff scheme works: 0 gaps, 0 send errors, diff payload
  about 10 % of the full snapshot.
- Typed errors propagate correctly: `focus_not_found` was shown as a typed
  `ApiError` banner and dismissed.
- CSP is enforced and not disabled; the embedded frontend works under it with
  `style-src 'self' 'unsafe-inline'` for Cytoscape/Svelte inline styles and
  `connect-src ipc: http://ipc.localhost`.
- An empty capability `permissions: []` is accepted and sufficient for the six
  app commands. No plugins are needed.
- Resync (resubscribe + snapshot) works and live ticks continue afterwards.
- `tauri-build` requires icons even without bundling; hooks were omitted and
  the frontend is built before `tauri build --no-bundle`.
- Single channel only; gap recovery and invalid-interval error display were not
  triggered live.

## 8. Process Roadmap demonstration results

- Real parent-child roadmaps from the Rust backend; no mock data in the UI.
- Verified live: node click highlights parent and children (green outlines) and
  labels incident edges, others dim; details panel shows identity, path, memory,
  CPU, threads, access and relationships with evidence notes; collapse/expand
  branches (collapsed nodes stay visible, 19 then 18 nodes hidden for the
  explorer roadmap); zoom in and recenter; fit on rebuild; process picker
  filter; real process start and exit with pinned last model; error banner.
- Typical density: `explorer.exe` roadmap = 26 nodes / 25 edges (6 children,
  18 grandchildren, 1 ghost parent); small text at auto-fit, readable with
  zoom or collapse.
- States are distinguished by colour, line style, shape and text — reported
  solid green, inferred dashed amber with reason label, ghost dashed grey.
- No module or resource edges exist or are drawn.
- Wheel zoom, drag pan, background-click clear, "Make focus" and the
  details-panel branch toggle on the final build were not individually
  exercised.

## 9. Architectural changes recommended

(Full detail in `ARCHITECTURE_RECOMMENDATIONS.md`.)

1. Split topology updates from value updates; virtualize or throttle the
   process list, and re-measure WebView2 CPU/memory (currently ~4–8 % of all
   cores and ~490 MB working set total for the app tree).
2. Keep default interval 1000 ms, minimum 250 ms; parallelize or trim sampling
   if faster updates are needed (29–37 ms per sample for 274–334 processes).
3. Define identity semantics for `creation_time_ms = None` (`pid:unknown`).
4. Decide whether the `unavailable` relationship state stays and when it is
   emitted.
5. Reduce default grandchild density in the first view or add "show more".
6. Keep the strict CSP and empty capability; add a real icon step and a clear
   build hook strategy for the product.
7. Add automated end-to-end tests, a gap → resync test, a PID-reuse soak test
   and performance regression guards.

## 10. Remaining blockers

No blockers stop Phase 1 from starting. Open items to settle first:

- Frontend efficiency: list re-render cost dominates; design the value-update
  path before building the real UI.
- Unverified identity for access-denied processes is a product/data decision.
- Live/long-running PID-reuse and soak evidence is missing (tests only).
- Automated integration/E2E test harness does not exist yet.
- Windows 10 and other hardware are untested.

## 11. Completion criteria check

| Criterion | Status |
| --- | --- |
| Real Windows processes are enumerated | Met (274–334 processes across sessions) |
| Process identities account for PID reuse | Met in model, diffs, CPU tracker and fixtures; live reuse not observed (disclosed) |
| Parent-child relationships are visualized | Met on real data |
| Frontend receives live Rust updates | Met (ordered Channel diffs, verified live) |
| Individual process inspection failures do not crash the app | Met (135 denied + exited process per sample handled live and in tests) |
| Roadmap supports basic interactions | Met for the exercised interactions; a few gestures untested (listed) |
| Performance measurements are documented | Met; unmeasured items listed |
| Limitations are clearly disclosed | Met (`KNOWN_LIMITATIONS.md` and each report) |

## 12. Final statement

The spike proves the technical foundations: native enumeration, honest partial
data, PID-reuse-safe identity, a transparent relationship engine, typed ordered
Tauri communication under a strict security configuration, and an interactive
roadmap on real process relationships. It also shows where the real cost is
(the WebView2 frontend and per-process sampling, not IPC) and where honesty
must be designed in (access-denied processes, missing parents, reported PPID
vs creator, short-lived processes). With the listed conditions addressed,
the architecture is ready for full Phase 1 development.
