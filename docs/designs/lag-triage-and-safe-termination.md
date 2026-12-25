# Lag Triage, Impact-Previewed Termination & Opt-In Elevation

* **Author:** git12-marker
* **Date:** 2026-12-25

## Overview

ProcessLens v0.1.2 is a strictly read-only Windows process explorer and interactive Process Graph. When a user's Windows PC starts lagging, ProcessLens currently shows only single-tick CPU and memory numbers and cannot stop runaway apps.

This feature updates ProcessLens's contract from **strictly read-only** to **read-only by default, with explicit user-confirmed process termination and opt-in elevation**, built around three capabilities:

1. **Lag Triage (standard-user, zero extra OS calls):** Maintain a 60-tick in-memory rolling history per verified `ProcessKey` to display CPU/memory sparklines, recent peaks, and live child-tree resource totals in Explorer and Details so users can immediately spot which app or process family is slowing down the PC.
2. **Impact-Previewed Termination (Single Process & Process Tree):** Add **End Process** and **End Process Tree** actions gated by a frozen pre-kill **Impact Preview** modal showing every affected descendant, hosted Windows services (using human-readable display names), and active network connections. Execution uses a two-phase backend confirmation token, re-verifies `ProcessKey` on the opened handle before terminating, blocks critical OS processes and ProcessLens's own UI subtree, and reports per-process results for partial tree outcomes.
3. **Opt-In Elevation ("Restart as Administrator"):** Keep standard-user launch as the default with zero UAC prompts at startup. Provide an explicit **Restart as Administrator** button (with Windows shield icon and a short plain-English explanation before UAC) that launches an elevated instance while keeping the current window open if the user cancels UAC.

## Analysis

Synthesized from 7 parallel Goldfish review lenses (`egm-design`, `egm-codebase-details`, `egm-zoom-out`, `egm-comprehension`, `egm-implementation-readiness`, `egm-structural`, `egm-inventive-catalyst`) and resolved with the author:

### Resolved Contradictions & Architecture Decisions

1. **Elevation Trade-Off (Accepted Compromise for v0.2):**
   - *Trade-off:* Restarting the existing Tauri + Svelte app via `ShellExecuteW("runas")` runs WebView2 as Administrator and resets in-memory 60-tick history on restart.
   - *Decision:* Keep the existing Tauri + Svelte UI (do not rewrite the UI engine) and ship a simple opt-in **Restart as Administrator** button for now, deferring a separate headless Admin helper executable to a future version.
   - *Required safety mitigations:* Resolve the executable path strictly inside Rust (`QueryFullProcessImageNameW`, stripping `\\?\`), set working directory to the executable folder, call `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`, isolate the elevated WebView2 User Data Folder so it never collides with or trusts the standard-user folder, keep the standard-user window alive until elevation succeeds (`ShellExecuteW > 32`), show a persistent Administrator badge in the elevated window, and warn beforehand that live sparkline history resets on restart.

2. **Non-Atomic Process Tree Termination & Bypassable UI Modals:**
   - *Conflict:* Windows cannot terminate an arbitrary process tree atomically, and exposing a raw `terminate_process` IPC command lets any WebView script skip the Svelte Impact Preview modal.
   - *Mitigation:* Use a two-phase backend gate (`prepare_terminate` builds an immutable `TerminationPlan` over verified `ProcessKey`s using `crates/core/src/tree.rs` anti-PID-reuse rules and mints a short-lived single-use `confirm_token`; `execute_terminate` consumes that token with rate limiting, never silently kills newly spawned unpreviewed branches, caps tree size/passes, and returns structured per-process outcomes recorded in an in-memory session audit log).

3. **Safety Guardrails & Read-Only Contract Split:**
   - *Mitigation:* Keep `SystemInspector` strictly read-only (`crates/core/src/inspector.rs`) and add a separate `ProcessTerminator` trait (with `MockTerminator` for safe unit tests). Split `crates/windows/src/handle.rs` mask tracking into `RECORDED_INSPECTION_MASKS` (still asserted zero write/terminate bits across all baseline/enrichment tests) vs. an isolated `open_process_for_terminate` (`PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE`). Re-verify `creation_time_ms` (or raw 100ns timestamp) and fail-closed `IsProcessCritical` on that exact open handle before calling `TerminateProcess`. Block PID 0/4, `%SystemRoot%\System32` core system binaries, ProcessLens's own PID, and all descendant `msedgewebview2.exe` processes.

4. **Ring Buffer Performance & Deadband Accuracy:**
   - *Mitigation:* Store the 60-tick ring buffer in `crates/core` (mirrored on `CpuTracker` with deterministic `retain_keys` eviction on exit) and feed it from a unified `record_sample` path covering `AppState::new`, `sampler_loop`, and `trigger_manual_sample` (avoiding `diff_rows` deadband gaps). Send only compact scalar `recent_peak_cpu`, `recent_peak_ram`, and live subtree totals in 500ms ticks; fetch full 60-point sparkline series on demand so IPC stays lean during lag.

5. **UX & Plain-Language Standards:**
   - Freeze Impact Preview content on open (`"Captured X seconds ago"`) so rows/buttons never jump under the cursor. Lead with a single plain-English summary (*"Ends 12 processes, stops 2 Windows services, closes 4 active connections"*), list all affected descendants (not just direct children), display Windows service display names, ban internal jargon (`ProcessKey`) from UI copy, label sparkline time windows (e.g., *"Last 60s since ProcessLens opened"*), and show plain-English outcomes for already-exited, PID-reused, hung, partial-tree, and access-denied cases.

6. **Settings & Schema Compatibility:**
   - Add `#[serde(default)]` to `SettingsDto` so future fields never silently wipe `settings.json` on upgrade; keep `SnapshotDto`/`TickDiffDto` additive or bump `SCHEMA_VERSION` cleanly; update `ui/src/lib/mockData.ts` with mock history, mock termination/partial-failure outcomes, and a mock elevation toggle.

### Ideal Final Result (IFR)

When a user's Windows PC lags, ProcessLens stays responsive, highlights the true runaway app or process family using 60-tick trends and tree totals, clearly explains what will stop before closing one process or a full process tree, and provides an opt-in Restart-as-Administrator escape hatch with clear explanation when an elevated process is involved.

## Goals vs. Non-Goals

* **In-Scope Goals:**
  * 60-tick in-memory rolling history per verified `ProcessKey` in `crates/core` with scalar peaks, live child-tree totals, and on-demand sparkline series in Explorer and Details.
  * Revised contract (`SECURITY.md`, `README.md`, `StatusBar.svelte`, `capabilities/default.json`, handle-mask tests): read-only by default, with explicit user-confirmed **End Process** and **End Process Tree**.
  * Frozen Impact Preview modal covering all descendants, Windows service display names, active network endpoints, and elevation status, enforced by a two-phase backend `prepare_terminate` -> `execute_terminate` token gate and in-memory session audit log.
  * Hard safety guardrails: isolated `PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE` opener, same-handle creation-time re-verification, fail-closed `IsProcessCritical`, `%SystemRoot%\System32` core system binary blocking, and self + WebView2 child subtree blocking.
  * Opt-in **Restart as Administrator** (`ShellExecuteW("runas")`) with pre-UAC plain-English explanation, isolated elevated WebView2 User Data Folder, UAC-cancel recovery, and persistent Administrator badge.
* **Out-of-Scope Non-Goals:**
  * Rewriting the Tauri + Svelte UI into a different GUI engine.
  * Separate headless elevated helper executable (deferred to a future release).
  * Live kernel ETW file/registry activity tracing or CPU stack profiling.
  * Arbitrary kernel handle closing or Windows service start/stop/restart control.
  * Mandatory Administrator elevation at startup (`requireAdministrator` manifest).
  * Persistent disk logging of process names/command lines or any telemetry/network calls.

## Alternatives Weighed

* **Rewriting the UI into a new native GUI engine:** Rejected by author — throws away 8,000+ lines of working Svelte 5 UI and still does not eliminate Windows UIPI/Admin-UI risks.
* **Separate tiny headless elevated helper binary:** Deferred by author — safer than elevating WebView2, but adds a second binary, pipe ACL security, and packaging complexity; deferred in favor of a simple opt-in "Restart as Administrator" button for now.
* **Mandatory startup elevation (`requireAdministrator`):** Rejected by author — forces a UAC prompt on every launch and breaks read-only-by-default usability.
* **Single-process termination only (deferring End Process Tree):** Rejected by author — users dealing with runaway multi-process apps or build tools need both single-process and process-tree termination.
* **Sending 60-tick arrays for all processes in every 500ms `TickDiffDto`:** Rejected during Goldfish review — bloats IPC payloads and slows UI rendering during lag.
* **Bolting `terminate_process` onto `SystemInspector`:** Rejected during Goldfish review — breaks `SystemInspector`'s read-only invariant; use a separate `ProcessTerminator` trait + `MockTerminator`.

## Key Decisions & Staging for Next Steps

* **Contract revision approved:** Transition from "strictly read-only" to "read-only by default, with explicit user-confirmed termination and opt-in elevation."
* **Elevation decision locked:** Keep Tauri + Svelte UI; add simple opt-in **Restart as Administrator** button with isolated elevated WebView2 UDF, pre-UAC explanation, and UAC-cancel safety; defer headless helper binary.
* **Termination scope locked:** Ship both **End Process** and **End Process Tree** with frozen `TerminationPlan`, two-phase backend `confirm_token`, same-handle `ProcessKey` + `IsProcessCritical` verification, self + WebView2 subtree protection, and structured per-process outcomes.
* **History architecture locked:** 60-tick ring buffer in `crates/core` fed via unified `record_sample`, scalar peaks/tree totals in ticks, on-demand sparkline series via IPC.
* **Pre-requisite bug fixes queued after brainstorm:** Fix `AppState::monitoring_dto` AB-BA lock order, `SettingsModal.svelte` `$effect` draft overwrite, and Drift Report doc/code cleanups before implementing new features.
