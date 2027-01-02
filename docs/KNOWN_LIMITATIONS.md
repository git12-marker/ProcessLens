# Known Limitations

This document describes the current architectural and platform limits of **ProcessLens v0.2.0-alpha.1** (native Rust desktop app using `egui`, `eframe`, and `wgpu`).

## 1. Read-only, offline scope

- **No process control or OS writes.** ProcessLens never terminates, suspends, injects into, or modifies processes, services, files, or registry keys.
- **No elevation prompt or background service.** The app runs strictly with the current user's privileges and installs no Windows service, driver, or updater.
- **Strictly offline.** ProcessLens makes zero network requests, sends zero telemetry, and requires no accounts.

## 2. Standard-user visibility and identity

- **Access limits (`AccessDenied` / `Not visible`).** In a standard (non-elevated) Windows session, protected processes and processes owned by other users or elevated sessions typically deny `PROCESS_QUERY_LIMITED_INFORMATION`. When unavailable, fields display explicitly as **Not visible** instead of fabricated defaults.
- **Unverified identity keys (`pid:unknown`).** When a process's creation time cannot be read, identity falls back to `pid:unknown`. PID reuse cannot be reliably detected for inaccessible processes, and links involving them are classified as **Inferred** (`TimestampsUnavailable`) rather than **Reported by Windows**.
- **Protected processes.** Windows security boundaries block inspection of command lines, modules, or memory for Protected Processes Light (PPL) and core OS processes even when running elevated.
- **Older Windows 10 builds (`< 19041`).** When `PROCESS_MEMORY_COUNTERS_EX2` is unavailable, Private Working Set reports **Not supported on this system** while Working Set and Commit remain available.

## 3. Periodic sampling and point-in-time metrics

- **Short-lived processes can be missed.** Sampling is timer-based without ETW or kernel event hooks. Processes that start and exit between two polling ticks never appear.
- **No history before launch & session-only bounds.** Only snapshots observed since ProcessLens started are retained in memory (cleared on exit, zero disk history):
  - Snapshot Comparison: max `8` snapshots and `4,000` total snapshot records.
  - Process History: max `1,000` buffered events (FIFO; oldest evicted with a dropped count).
  - Sparklines: `60` samples per process, max `1,024` live series, and max `128` exited series (active selection/focus protected).
- **Observation times vs. kernel event times.** Process History timestamps reflect the polling tick when a change was observed, not exact OS process-creation or termination event times.
- **CPU percentage scale and warm-up.** CPU is reported as a share of all logical processors (0–100%), not per-core, and may differ from Task Manager's display. Newly observed processes report `AwaitingNextSample` until a second sample arrives.
- **Point-in-time snapshots.** CPU and memory values reflect the delta/sample at polling ticks; brief spikes between ticks are not captured.

## 4. Relationship inference and data collection

- **Reported PPID is not cryptographic proof of creation.** Windows records a parent PID that a process creator can spoof or that can point to a reused PID after the original parent exits. ProcessLens shows **Reported by Windows** when timestamps corroborate the link and **Inferred** otherwise.
- **`1000 ms` timestamp tolerance.** Processes created within `1000 ms` of their reported parent are classified as **Inferred** (`TimestampsTooClose`) even when the relationship is real, because coarse or near-simultaneous timestamps cannot rule out reuse.
- **PID reuse detection.** If a reported parent's creation time is more than `1000 ms` newer than the child's, the link is rejected as `PidReused`.
- **Offline embedded-only signature checks.** Authenticode verification checks only embedded signatures against locally cached certificates. Catalog signatures and online revocation/timestamp checks are not performed in `v0.2.0-alpha.1`.
- **Uncollected runtime activity.** File handles, live file/registry activity, and process command lines (unless enabled via the opt-in Windows crate feature) are not collected in `v0.2.0-alpha.1`.

## 5. Process Graph readability caps

- **Ancestry depth.** The graph shows up to `5` ancestors by default (configurable from `1` to `32`, and clamped to `3` initially in narrow windows).
- **Direct children cap.** Up to `8` direct children render directly on the canvas by default (configurable up to `24`). Additional children group into a `+N more children` overflow node; the full list is always available in the **Inspector** (**Children** tab) and **Outline** view.
- **Expanded resource hub previews.** Expanded **Modules**, **Network**, and **Services** hubs preview up to `12` items on the canvas and show a concise truncation subtitle (`12 of N · Inspector`). Full searchable lists are available in the **Inspector**.

## 6. Rendering and platform support

- **Windows desktop target.** Full inspection and live monitoring are Windows 10/11 only (`crates/windows`). On Linux and macOS, only the platform-independent core crate (`processlens-core`) is checked and tested in CI.
- **Graphics backend.** The native UI prefers `wgpu` DirectX 12 and falls back to software WARP when hardware acceleration is unavailable. Frame rate and memory usage depend on driver support and live process count.
