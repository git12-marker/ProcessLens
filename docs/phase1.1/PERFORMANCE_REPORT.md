# Phase 1.1 — Performance Report

All numbers below are **measured** on the machine described in §1 during the
session on 2026-12-22. Figures that were not measured are listed in §8.

## 1. Hardware and software

| Item | Value |
| --- | --- |
| OS | Windows 11 Home, version 10.0.26300, x64 |
| CPU | Intel N150, 4 cores / 4 logical processors (low-power CPU) |
| RAM | 7.75 GB |
| WebView2 Runtime | 159.0.4402.72 |
| Rust | rustc / cargo 1.100.1 (MSVC toolchain), release profile |
| Tauri | 2.13.1 (`tauri-runtime-wry` 2.14.0, `wry` 0.58.2), `tauri-build` 2.8.1 |
| windows crate | 0.101.0 |
| Node / npm | v26.14.0 / 11.21.3 (build only) |
| Frontend | Svelte 5.63.0, Vite 8.4.5, Cytoscape.js 3.35.1 |
| Build | `tauri build --no-bundle`; exe 8,691,712 bytes |
| Session | normal, non-elevated user; other desktop apps were running (the machine was not idle, only this spike was controlled) |
| Test process counts | ~274 baseline processes, 334 with 60 extra idle `ping` processes, 274–286 in the live app |

## 2. Methodology

1. **Enumeration benchmark** (`prototype/windows/src/bin/bench.rs`, release
   build): measures wall time of `WindowsSampler::sample()` only — no UI, no
   IPC. Parameters: 3 warmup samples, 40 measured samples, 50 ms sleep before
   each sample, gap increases the CPU delta window. Phase 1: baseline. Phase 2:
   spawn 60 idle `ping -n 120 127.0.0.1` children (stdout/stderr/stdin null),
   wait 800 ms, repeat the same 43 samples. The bench kills only its own
   children at the end. Command: `bench.exe 60 40`. One run per phase.
2. **Live app overhead** (PowerShell script, temp file outside the project):
   every sample walks `Win32_Process` parent links to build the process tree of
   the app exe (app + its `msedgewebview2` children), then reads
   `Get-Process` for CPU (`TotalProcessorTime`), working set, private bytes,
   threads and handles. Two snapshots ~30 s apart give CPU delta.
   `CPU % of all cores = ΔCPU seconds / elapsed seconds / 4 × 100`.
   The app was live at 1000 ms interval with `explorer.exe` focused and then at
   250 ms interval with the same focus; one 30 s measurement per interval.
3. **App-reported metrics** (status bar and `get_metrics`): backend `sample`
   time (p50/p95 of recent ticks), `tick gap` (time between loop iterations,
   rolling window of 600), diff `payloadBytes` (serialized `TickDiffDto` size),
   roadmap build time (`get_roadmap` core call), channel send errors; frontend
   `channel→UI` latency (`Date.now() − sampledAtMs` at receipt) and `ping`
   round trip (`performance.now()` around `invoke('ping')`).
4. **Behaviour under creation/termination**: a `ping` process was started
   externally, focused in the app, and terminated; the list, roadmap and focus
   behaviour were inspected across ticks.

## 3. Enumeration benchmark (release, sampler only)

`sample_us_*` = microseconds; shown in milliseconds below.

| Phase | Processes | Accessible / denied / exited (max) | min | median | p95 | max | mean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Baseline | 274 in all 40 samples | 138 / 135 / 1 | 19.3 ms | 29.4 ms | 48.6 ms | 54.0 ms | 31.9 ms |
| +60 idle `ping` children | 334 in all 40 samples | 198 / 135 / 1 | 24.1 ms | 36.7 ms | 58.4 ms | 263.5 ms | 43.0 ms |

Raw values: baseline 19,335 / 29,366 / 48,609 / 54,039 µs (min/median/p95/max),
mean 31,856.5 µs; with extra children 24,069 / 36,683 / 58,400 / 263,510 µs,
mean 43,024.3 µs. The 263.5 ms maximum in phase 2 is a single outlier during
the phase (the mean is inflated by it: without that sample the mean would be
close to the median); no cause was recorded. CPU values were available for all
accessible processes from the second sample onward (138 and 198 in the last
sample), which confirms the delta tracker.

Observation: cost grows roughly with process count — +60 processes (+22 %)
raised the median by ~25 % (29.4 → 36.7 ms), about 0.12 ms per extra process.
The per-process `OpenProcess` + query calls dominate; the Tool Help snapshot
itself is not measured separately.

## 4. Live app overhead (external measurement, 30 s windows)

Focus: `explorer.exe` live roadmap; app had been running for several minutes.

### 1000 ms interval

| Component | Processes | CPU time | CPU % of all 4 cores | Working set | Private bytes | Threads | Handles |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `processlens-spike.exe` (Rust backend) | 1 | 0.906 s / 30.64 s | 0.739 % (≈ 3.0 % of one core) | 30.0 MB | 5.8 MB | 14 | 339 |
| WebView2 children | 6 | 4.359 s | 3.558 % | 464.9 MB | 231.3 MB | — | — |
| **Tree total** | **7** | **5.265 s** | **4.296 %** | **494.9 MB** | **237.1 MB** | **156** | **3480** |

### 250 ms interval

| Component | Processes | CPU time | CPU % of all 4 cores | Working set | Private bytes | Threads | Handles |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `processlens-spike.exe` (Rust backend) | 1 | 2.750 s / 30.47 s | 2.257 % (≈ 9.0 % of one core) | 28.4 MB | 6.0 MB | 14 | 339 |
| WebView2 children | 6 | 7.250 s | 5.950 % | 461.0 MB | 268.4 MB | — | — |
| **Tree total** | **7** | **10.000 s** | **8.206 %** | **489.4 MB** | **274.4 MB** | **155** | **3493** |

Interpretation:

- The Rust backend is small in memory (28–30 MB working set, ~6 MB private).
  Its CPU cost follows the sample rate (0.74 % → 2.26 % of all cores, i.e.
  ~3 % → ~9 % of one core), consistent with a ~29 ms sample every 1000 ms /
  250 ms plus diff serialization.
- Most of the memory and CPU is the WebView2 runtime (6 helper processes,
  ~461–465 MB working set). WebView2 CPU rose from ~3.6 % to ~6.0 % of all
  cores when intervals dropped to 250 ms. The likely cause is the frontend
  re-rendering the 276-row process list and details on every tick (the row
  object is replaced each tick); this is a hypothesis, not isolated by a
  separate experiment.
- Total tree cost on this 4-core N150: ~4.3 % of all cores at 1000 ms and
  ~8.2 % at 250 ms (about 1/5 and 2/5 of one core).

### Effect of the roadmap rebuild optimisation (before/after)

After the first live session, the frontend was changed to (a) refetch the
roadmap only when the displayed topology can change and (b) rebuild the
Cytoscape graph only when its structural signature changes. Measured effect:

| Configuration | Tree CPU % before | Tree CPU % after | Change |
| --- | --- | --- | --- |
| 1000 ms | 4.334 % (5.453 s / 31.46 s) | 4.296 % (5.265 s / 30.64 s) | −0.04 pt (within noise) |
| 250 ms | 8.731 % (10.672 s / 30.56 s) | 8.206 % (10.000 s / 30.47 s) | −0.53 pt |

The expected large win did **not** appear. The change removes unnecessary
roadmap fetches and Cytoscape rebuilds, but the per-tick update of the process
list and details remains, so the frontend cost is dominated by other work
(likely the list re-render). Backend app CPU was essentially unchanged
(0.571 % → 0.739 % at 1000 ms; 2.224 % → 2.257 % at 250 ms), which is
consistent with sampling dominating the backend.

## 5. IPC payload and latency

| Metric | Measured |
| --- | --- |
| Full snapshot (`get_snapshot`) / first diff (all rows added) | 108.0 KB |
| Steady-state diff payload | 7.1–24.9 KB (observed: 14.7, 20.2, 10.6, 9.0, 21.9, 13.8, 8.0, 9.5, 7.7, 12.9, 7.1, 13.4, 9.3 KB); typically ~10 KB |
| Rows per steady-state diff | +0–3 added, 0–1 removed, 17–49 changed |
| `channel→UI` latency at 1000 ms | 2–11 ms observed (4, 8, 4, 5, 3, 11, 2, 3, 5, 6 ms) |
| `channel→UI` latency at 250 ms | 2–6 ms typical (2, 6 ms), one 89 ms sample while the UI was busy |
| `ping` round trip | 13.20 ms (first call), 8.30 ms (second call) |
| Backend `sample` p50 / p95 (app metrics) | 28.7–32.0 ms / 38.9–78.0 ms |
| Backend `tick gap` p50 / p95 | 295–303 ms / 1047–1101 ms (rolling window mixing 1000 ms and 250 ms phases) |
| Roadmap build (`get_roadmap` core call) | 156–289 µs |
| Channel send errors | 0 |
| Sequence gaps / automatic resyncs | 0 / 0 (one manual resync, no gap) |

`channel→UI` latency is wall-clock (`Date.now() − sampledAtMs`), so it includes
the sampler thread hand-off, IPC serialization, WebView2 event dispatch and JS
scheduling; it does not include the sampling time itself.

## 6. Graph rendering behaviour

- Explorer roadmap with default options: 26 nodes / 25 edges (focus, ghost
  parent, 6 children, 18 grandchildren) after one child exited; the session
  started with 7 children. Collapsing the children with grandchildren hid
  19 nodes (later 18) and left 8 visible nodes (focus, ghost, 6 children),
  which produced much larger node labels.
- Rendering is a full element rebuild plus `fit` only when the structural
  signature changes (focus id, node id/name/kind/role/child count, edges +
  states/reasons, collapsed set). Selection changes only toggle classes.
- Frame rate, pan/zoom smoothness and render time were **not** measured with a
  profiler. Visual inspection after rebuilds showed no visible freeze in the
  test session; CPU cost is in §4.
- Dense graphs: with 26 nodes in a 1320×880 window the auto-fit shrinks the
  text; the view is readable but small. Collapse and zoom are needed for dense
  focus nodes.

## 7. Behaviour under process creation and termination

- A `ping` process was started from outside the app. It appeared in the list
  within one tick (rows 285 with it present) and, when focused, its roadmap
  built with a ghost parent (PID 17388) and a `conhost.exe` child inferred at
  21 ms.
- Terminating the focused process removed it and its child from the list on the
  next ticks (rows back to 284, later 274–277 as other processes changed). The
  app marked the focus as exited, kept the last roadmap, showed the overlay and
  `exited · last model`, and kept receiving ticks (no gap, no error banner).
- Another observed live removal: `Photos.exe` exited during the session;
  `explorer.exe`'s child count changed from 7 to 6 in the next roadmap.
- No crash, hang, or error banner occurred during process creation/termination.

## 8. Not measured

- Startup time (launch to first usable roadmap) and first-graph render time.
- Long-duration behaviour: measurements cover ~30 s windows and a session of
  roughly one hour; no multi-hour memory-growth test.
- Other hardware, Windows 10, elevated sessions, high-core-count CPUs, >400
  processes, or a machine with a different WebView2 version.
- A statistically meaningful distribution: one 30 s run per configuration; the
  bench is one run per phase on a machine with background applications.
- Per-call costs inside the sampler (Tool Help vs `OpenProcess` vs
  `GetProcessTimes` vs `GetProcessMemoryInfo` vs path query), single-threaded
  vs parallel enumeration.
- Frontend render/frame timing, memory over time in WebView2, and the isolated
  cause of WebView2 CPU (list re-render hypothesis not proven).
- Disk I/O, GPU usage, energy consumption.
- Network, installer size, or performance with history/database (out of scope).
