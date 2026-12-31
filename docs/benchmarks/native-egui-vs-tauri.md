# ProcessLens Native (`egui` + `wgpu`) vs. Tauri (WebView2) Benchmark Report

All figures below were **measured on 2026-12-30** on the hardware described in §1 unless explicitly marked as **cited Phase 1.1 baseline** from [`docs/phase1.1/PERFORMANCE_REPORT.md`](../phase1.1/PERFORMANCE_REPORT.md) or **not measured**.

## 1. Hardware, Software, and Tested Binaries

| Item | Value |
| --- | --- |
| OS | Microsoft Windows 11 Home Single Language, version `10.0.26300`, 64-bit (`x64`) |
| CPU | Intel(R) N150 (4 physical cores / 4 logical processors) |
| RAM | 7.75 GB |
| GPU / Driver | Intel(R) Graphics (`driver 32.0.101.6129`) |
| Active `wgpu` Adapter | `Intel(R) Graphics (Dx12/IntegratedGpu)` (`wgpu 30.0`, DX12-only backend, `MemoryHints::MemoryUsage`; WARP fallback not triggered) |
| WebView2 Runtime | `159.0.4402.78` |
| Rust Toolchain | `rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1`, release profile |
| Native Binary | `target/release/processlens-native.exe` (`14,448,128` bytes, `eframe 0.38.1` / `egui 0.38.1` / `wgpu 30.0`) |
| Tauri Binary (v0.1.2) | `..\..\target\release\processlens.exe` (`9,297,920` bytes, Tauri 2 + Svelte `5.63.0` + Cytoscape `3.35.1`) |
| Session | Normal, non-elevated user; ~263–267 live OS processes during runs |

## 2. Methodology and Exact Commands

Measurements follow the external PowerShell process-tree methodology of [`docs/phase1.1/PERFORMANCE_REPORT.md`](../phase1.1/PERFORMANCE_REPORT.md), automated in [`scripts/bench-native-vs-tauri.ps1`](../../scripts/bench-native-vs-tauri.ps1):

1. **Build & Run Command:**
   ```powershell
   $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
   cargo build -p processlens-native --release
   powershell -ExecutionPolicy Bypass -File .\scripts\bench-native-vs-tauri.ps1
   ```
2. **Process-Tree Collection:** For each launched root PID, the harness walks `Win32_Process` `ParentProcessId` links recursively and queries `Get-Process` (`WorkingSet64`, `PrivateMemorySize64`, `TotalProcessorTime`, `Threads.Count`, `HandleCount`).
3. **30 s Steady-State Window:** Each timed scenario waits `3 s` for startup warmup, captures Snapshot 1, sleeps `30 s`, captures Snapshot 2, and computes:
   $$\text{CPU \% (all cores)} = \frac{\Delta \text{TotalProcessorTime (s)}}{\Delta \text{Wall Time (s)} \times 4} \times 100$$
4. **Configuration Control:** Both binaries share `%APPDATA%\app.processlens.desktop\settings.json`. The script backs up the existing file, writes UTF-8 (no BOM) test configs (`refreshIntervalMs`: `1000`, `500`, or `null` + `startPaused: true`), and restores the original file in `finally`.
5. **Measured-Now vs. Cited-Baseline Scope:** Both `processlens-native.exe` and `processlens.exe` were measured live side-by-side in **Explorer view** (the default startup view; neither binary auto-opens Process Graph via CLI flags). Phase 1.1 figures from [`docs/phase1.1/PERFORMANCE_REPORT.md`](../phase1.1/PERFORMANCE_REPORT.md) (measured interactively with `explorer.exe` Process Graph focused) are shown alongside as **cited baseline** for reference.

---

## 3. Target Budgets vs. Measured Results

| Metric | §11 Target Budget | Native `egui` (Measured Now) | Tauri v0.1.2 (Measured Now, Explorer) | Tauri Phase 1.1 (Cited Baseline, Graph) | Budget Status |
| --- | --- | ---: | ---: | ---: | --- |
| **Process count** (live 1 s) | **1** | **1** app (pre-fix benchmark tree included `+ 1 conhost.exe`\*) | 8 (`1` + `7` WebView2) | 7 (`1` + `6` WebView2) | **Pass** (fixed\*) |
| **Working set** (live 1 s) | **≤ 70 MB** | **143.48 MB** root (`153.30 MB` tree\*) | 453.32 MB | 494.9 MB | **Miss** (−66.2% vs Tauri) |
| **Private bytes** (live 1 s) | **≤ 45 MB** | **129.34 MB** root (`130.89 MB` tree\*) | 215.45 MB | 237.1 MB | **Miss** (−39.2% vs Tauri) |
| **CPU %** (4 cores, live 1 s) | **≤ 1.5%** | **0.452%** | 1.318% | 4.296% | **Pass** (3.3× headroom) |
| **CPU %** (4 cores, live 500 ms) | *(stress)* | **0.724%** | 2.999% | — *(250 ms was 8.206%)* | **4.1× lower** than Tauri |
| **Paused idle repaints/sec** | **0 repaints/s** | **0 repaints/s** steady-state (`17` startup; `ticks=0, polls=1`) | N/A (not instrumented) | N/A | **Pass** |
| **Paused idle CPU %** | **≤ 0.1%** | **0.000%** | 0.672% | N/A | **Pass** |
| **Cold start** (first painted table) | **≤ 400 ms** | **484.4 ms** median (`471.8–504.4 ms`) | N/A (`158.93 ms` HWND proxy only\*\*) | Not measured (§8) | **Miss** (+84.4 ms) |
| **Sampler median** (~267 procs) | **≤ 35 ms** | **16.32 ms** (`10.40–20.96 ms`) | — | ~29.4 ms (`bench.exe`) | **Pass** (2.1× headroom) |
| **Frame time** (1k scroll / 120-node pan/zoom) | **< 16.6 ms p95** | **Not measured** (no CLI driver\*\*\*) | Not measured | Not measured (§8) | **Gap** |

\* **Console-subsystem child note (`conhost.exe`) — resolved in final fix wave:** During the benchmark run recorded in §4, `crates/native/src/main.rs` omitted `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`, so standalone launches spawned one `conhost.exe` child (`9.82 MB` WS, `1.55 MB` Priv, `0.000%` CPU). The final fix wave enabled `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in `crates/native/src/main.rs`; standalone release launches now spawn `0` child processes (`count=0`, strictly `1` process), while redirected `--diagnostics` stderr output continues to print `[first_populated_frame]` and `[exit]` cleanly. Table rows in §4 retain the historical measurements from that benchmark run.  
\*\* **Tauri cold start:** `processlens.exe` has no `--diagnostics` hook; `158.93 ms` measures only Win32 `MainWindowHandle != 0` before WebView2 loads HTML/JS/Svelte and renders rows.  
\*\*\* **Frame times:** Neither binary exposes CLI automation for continuous 1,000-row scrolling or 120-node graph pan/zoom frame-time telemetry (see §5).

---

## 4. Detailed Scenario Breakdown

### 4.1 Cold Start (5 Sequential Runs @ 1,000 ms)

- **Native (`processlens-native.exe --diagnostics --bench-exit-after=3`):**
  - Individual `cold_start_ms` (`first_populated_frame`): `504.4`, `503.9`, `481.6`, `484.4`, `471.8` ms
  - **Min:** `471.8 ms` | **Median:** `484.4 ms` | **p95:** `504.4 ms` | **Max:** `504.4 ms` | **Mean:** `489.22 ms`
  - Adapter: `Intel(R) Graphics (Dx12/IntegratedGpu)` | Processes observed: `267`
  - Sampler `last_sample_us` across the 10 cold-start & exit captures (`10.40–20.96 ms`): **Min:** `10.40 ms` | **Median:** `16.32 ms` | **p95:** `20.96 ms` | **Mean:** `15.18 ms`
- **Tauri (`processlens.exe`, HWND creation proxy only):**
  - Individual `MainWindowHandle != 0`: `239.88`, `143.66`, `94.19`, `158.93`, `188.55` ms
  - **Min:** `94.19 ms` | **Median:** `158.93 ms` | **p95:** `239.88 ms` | **Mean:** `165.04 ms` (does not include WebView2 page load or first populated table paint)

### 4.2 Live Explorer @ 1,000 ms (30 s Window)

| Component | Processes | CPU Time / Window | CPU % (4 cores) | Working Set | Private Bytes | Threads | Handles |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Native** `processlens-native.exe` | 1 | `0.5469 s / 30.22 s` | **0.452%** | **143.48 MB** | **129.34 MB** | — | — |
| Native child (`conhost.exe`\*) | 1 | `0.0000 s` | 0.000% | 9.82 MB | 1.55 MB | — | — |
| **Native Tree Total** | **2** | **0.5469 s** | **0.452%** | **153.30 MB** | **130.89 MB** | **21** | **519** |
| Tauri `processlens.exe` | 1 | `0.2969 s / 30.23 s` | 0.246% | 28.52 MB | 6.21 MB | — | — |
| Tauri `msedgewebview2.exe` children | 7 | `1.2969 s` | 1.072% | 424.80 MB | 209.23 MB | — | — |
| **Tauri Tree Total (Measured Now)** | **8** | **1.5938 s** | **1.318%** | **453.32 MB** | **215.45 MB** | **170** | **3,578** |

Native `--diagnostics`: `[first_populated_frame]` `cold_start_ms=491.4 processes=267 repaints=1 ticks=0 polls=1 last_sample_us=16058`; `[exit]` (~35 s): `repaints=102 ticks=33 polls=34 last_sample_us=10376 worker_skipped=0`.

### 4.3 High-Rate Live Stress @ 500 ms (30 s Window)

| Component | Processes | CPU Time / Window | CPU % (4 cores) | Working Set | Private Bytes | Threads | Handles |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Native** `processlens-native.exe` | 1 | `0.8750 s / 30.22 s` | **0.724%** | **143.41 MB** | **129.41 MB** | — | — |
| Native child (`conhost.exe`\*) | 1 | `0.0000 s` | 0.000% | 9.82 MB | 1.54 MB | — | — |
| **Native Tree Total** | **2** | **0.8750 s** | **0.724%** | **153.23 MB** | **130.95 MB** | **21** | **521** |
| Tauri `processlens.exe` | 1 | `0.7188 s / 30.22 s` | 0.595% | 28.59 MB | 5.93 MB | — | — |
| Tauri `msedgewebview2.exe` children | 7 | `2.9062 s` | 2.404% | 475.08 MB | 254.17 MB | — | — |
| **Tauri Tree Total (Measured Now)** | **8** | **3.6250 s** | **2.999%** | **503.66 MB** | **260.10 MB** | **171** | **3,603** |

Native `--diagnostics`: `[first_populated_frame]` `cold_start_ms=527.9 processes=266 repaints=1 ticks=0 polls=1 last_sample_us=16989`; `[exit]` (~35 s): `processes=264 repaints=168 ticks=66 polls=67 last_sample_us=9411 worker_skipped=0`.

### 4.4 Paused Idle (30 s Window, `refreshIntervalMs: null`, `startPaused: true`)

| Component | Processes | CPU Time / Window | CPU % (4 cores) | Working Set | Private Bytes | Threads | Handles |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Native** `processlens-native.exe` | 1 | `0.0000 s / 30.20 s` | **0.000%** | **141.39 MB** | **127.62 MB** | — | — |
| Native child (`conhost.exe`\*) | 1 | `0.0000 s` | 0.000% | 16.44 MB | 2.39 MB | — | — |
| **Native Tree Total** | **2** | **0.0000 s** | **0.000%** | **157.83 MB** | **130.01 MB** | **23** | **573** |
| Tauri `processlens.exe` | 1 | `0.0000 s / 30.22 s` | 0.000% | 27.89 MB | 5.26 MB | — | — |
| Tauri `msedgewebview2.exe` children | 7 | `0.8125 s` | 0.672% | 388.41 MB | 178.25 MB | — | — |
| **Tauri Tree Total (Measured Now)** | **8** | **0.8125 s** | **0.672%** | **416.30 MB** | **183.51 MB** | **171** | **3,572** |

**Native `--diagnostics` verification of zero steady-state idle polling/repaints:**
- `4 s` paused baseline run: `repaints=36, ticks=0, polls=1, last_sample_us=19238`.
- `35 s` paused benchmark run: `[first_populated_frame]` `repaints=1, ticks=0, polls=1`; `[exit]` `repaints=17, ticks=0, polls=1, last_sample_us=18005`.
- Additional verification (`5 s` vs `15 s` paused runs): both ended with identical `repaints=36, ticks=0, polls=1`.
- Conclusion: All `17–36` repaints occur during the initial window creation, AccessKit/focus activation, and baseline `QuickDetail` worker completion in the first second. After startup settles, **steady-state idle performs `0` OS polls and `0` repaints/sec** (`0.000%` CPU), whereas Tauri's WebView2 helpers still consume `0.672%` CPU (`0.8125 s` over 30 s) while paused.

### 4.5 `--mock` Mode Diagnostics (10 s Window)

Running `processlens-native.exe --mock --diagnostics --bench-exit-after=10` (2 s warmup + 8.19 s window, `1,000 ms` interval):
- `DemoMockInspector` populated `28–29` deterministic processes (`cold_start_ms=480.4 ms`, `last_sample_us=26–31 µs`).
- Tree metrics: `2` processes (`142.35 MB` root + `9.84 MB` `conhost.exe` = `152.19 MB` WS; `128.43 MB` + `1.56 MB` = `129.98 MB` Priv), `0.191%` CPU (`0.0625 s / 8.19 s`), `21` threads, `515` handles.
- Diagnostics at exit: `repaints=57, ticks=11, polls=12, worker_skipped=0`.

---

## 5. Missed Budgets, Driver Observations, and Open Gaps

1. **Working Set (`143.48 MB` vs `≤ 70 MB`) and Private Bytes (`129.34 MB` vs `≤ 45 MB`):**
   - Even with `wgpu::MemoryHints::MemoryUsage` and the trimmed `wgpu` DX12-only dependency (`default-features = false, features = ["std", "dx12", "wgsl"]`), `Intel(R) Graphics (Dx12/IntegratedGpu)` driver `32.0.101.6129` allocates ~128–130 MB of private commit and ~141–143 MB working set inside `processlens-native.exe` at idle and under load.
   - Note that relative to Tauri v0.1.2 (`453.32–503.66 MB` WS, `215.45–260.10 MB` Priv), native still cuts total working set by **66–70%** and private bytes by **39–50%** (with zero WebView2 helper processes). Further reduction below `70 MB` WS / `45 MB` Priv would likely require a lighter 2D backend (e.g., `softbuffer`/CPU or raw D3D11/Direct2D) or DX12 memory-pool tuning, which should be evaluated before cutover if strict `≤ 70 MB` WS is required on Intel integrated GPUs.
2. **Cold Start (`484.4 ms` median vs `≤ 400 ms`):**
   - Across 5 controlled runs, `first_populated_frame` median was `484.4 ms` (`471.8–504.4 ms`; earlier isolated runs ranged `328.1–471.1 ms` depending on system cache/background load). On this 4-core N150, DX12 adapter/device/pipeline initialization + static Windows font loading + the initial `~16.3 ms` OS snapshot puts typical cold start ~84 ms above the `400 ms` budget.
3. **Standalone `conhost.exe` Child Process (Resolved in Final Fix Wave):**
   - Historical §4 measurements captured a `conhost.exe` child (`9.82 MB` WS, `1.55 MB` Priv, `0%` CPU) because `crates/native/src/main.rs` previously omitted `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`. Enabling that attribute eliminated the child process (`0` children verified via `Get-CimInstance Win32_Process`), while preserving redirected `--diagnostics` output on stderr.
4. **Interactive 1,000-Row Scroll & 120-Node Graph Pan/Zoom Frame Times (Not Measured):**
   - `DemoMockInspector` (`--mock`) models ~30 realistic processes rather than 1,000 rows, and neither binary has CLI flags to automate continuous table scrolling or 120-node graph pan/zoom while recording per-frame p50/p95 durations. If cutover requires numeric `< 16.6 ms` p95 proof, add a scripted frame-timing test/flag (`--bench-scroll` / `--bench-graph-120`) or measure interactively with GPU/frame profiling before final sign-off.
