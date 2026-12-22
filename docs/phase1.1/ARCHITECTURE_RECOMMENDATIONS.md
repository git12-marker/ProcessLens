# Phase 1.1 — Architecture Recommendations

For the Phase 0.1 architecture package (`phase0.1/`, ADR-014 … ADR-023). This
file proposes changes; it does not modify those historical documents.

## 1. Confirmations (keep as decided)

| Decision | Evidence from the spike |
| --- | --- |
| ADR-014 — native baseline instead of `sysinfo` | Documented APIs cover name, PID, PPID, path, creation time, memory, CPU and access status. Per-field `unavailable` handling works on ~49 % denied processes. |
| ADR-015 — layout in TypeScript | Preset column layout is deterministic, tested (5 vitest tests) and needs no backend coordinates. |
| ADR-017 — strict CSP + ordered `Channel` | The CSP works with embedded assets; the Channel delivered ordered diffs with 0 send errors and 0 gaps; diffs are ~10 KB vs 108 KB full snapshot. |
| ADR-020 — "Reported by Windows" wording | Used on every reported edge with the "not proof of creator" note; also enforced in core text. |
| ADR-023 — crates core / windows / app | The three-crate split worked; `core` is OS-free and fast to test (15 tests in milliseconds); `windows` is isolated; the app crate is thin. |
| ADR-016 — node caps | Caps are necessary. The spike test found and fixed an overshoot bug (nodes exceeded `maxTotalNodes`); keep caps enforced in core with a dedicated test. |

## 2. Recommended changes before Phase 1 starts

### R1 — Separate "topology updates" from "value updates" in IPC and UI (high priority)

Evidence: WebView2 was the dominant cost in the live app (3.6–6.0 % of all
cores; ~461–465 MB working set). Skipping unnecessary roadmap refetches and
Cytoscape rebuilds changed tree CPU by only about 0.5 percentage point at
250 ms. The likely remaining cost is the per-tick update of the ~276-row process
list and details (hypothesis, not isolated by experiment).

Recommendation:

- Make the roadmap itself topology-driven: refetch/rebuild when processes enter
  or leave the visible graph or links change (already done in the spike).
- For values (CPU, memory, thread count), either send a slim value update
  (`keyId → cpuPercent, memory`) separate from the structural diff, or update
  live values in the details panel only and refresh list rows at a lower rate
  (for example every 2–5 s).
- Virtualize the process list (render only visible rows) or stop re-creating
  the whole list array when only values changed.
- Measure again with a profiler after each change; treat the list re-render
  hypothesis as unproven until measured.

### R2 — Default sampling interval and cost control (high priority)

Evidence: `sample()` median is 29.4 ms for 274 processes and 36.7 ms for 334
(about 0.12 ms per process); backend CPU is ~3 % of one core at 1000 ms and
~9 % at 250 ms on a 4-core N150.

Recommendation:

- Default to 1000 ms; keep 250 ms as the minimum and warn that it raises CPU.
- Parallelize per-process inspection with a small bounded worker pool (for
  example 2–4 threads) using the same documented APIs; this should cut wall
  time where many processes are accessible, but it must be measured.
- Consider skipping expensive per-process calls for rows whose values are not
  displayed (for example only query memory for processes in the current view).
- Do not lower the interval below 250 ms without new measurements.

### R3 — Identity for processes without a creation time (high priority)

Evidence: inaccessible processes use `pid:unknown`; if such a PID is reused by
another inaccessible process, the two instances are indistinguishable.

Recommendation:

- Treat `creation_time_ms: None` as "identity unverified" in the model and UI.
- Define diff semantics for unverified keys explicitly (for example never merge
  two snapshots' unverified key as "same process"; mark the row as unverified
  and require a name/PPID change to show as changed or remove+add). Decide this
  with the owner before Phase 1 data-layer work.
- Never use a fallback timestamp (zero or sample time) to fake identity.

### R4 — Define when a relationship is `unavailable` (medium)

The enum and style exist, but the engine never emits it. Decide either to
remove it from the public model or specify the cases (for example parent exists
only as an unverified key). Keeping an unused state in the UI is misleading.

### R5 — Roadmap default density (medium)

Evidence: an `explorer.exe` roadmap with defaults has 26 nodes / 25 edges and
becomes small at auto-fit; collapsing branches helps a lot.

Recommendation:

- Keep the caps, but consider `maxGrandchildrenPerChild` 2–3 for the initial
  view with an explicit "show more" action, or show grandchildren only for the
  selected child.
- Keep the "What this view does not claim" limits list; it proved valuable in
  the live demo.

### R6 — Build and packaging pipeline (medium)

- Keep `npm run build` in `ui/` then `tauri build --no-bundle` for the spike;
  for the product, decide the hook strategy deliberately (for example run the
  Tauri CLI from a workspace root where `beforeBuildCommand` has a defined
  working directory) and document it.
- Add a real icon asset step; `tauri-build` requires `src-tauri/icons/icon.ico`
  even without bundling.
- Pin tool versions with lockfiles (`Cargo.lock`, `package-lock.json`).
- Keep `capabilities/default.json` with `permissions: []` as the baseline; the
  spike proved empty permissions work. Add core/plugin permissions only when a
  feature actually needs them.
- Keep the CSP; `style-src 'unsafe-inline'` is needed by Cytoscape/Svelte
  inline styles.

### R7 — Testing for Phase 1 (medium)

Add, on top of the spike's unit and fixture tests:

- An automated end-to-end test for the command layer and at least the critical
  UI flows (currently manual only): error propagation, gap → resync (force a
  gap), pause/resume, interval change, focus exit pinning.
- A PID-reuse test that does not rely on luck: a long-running soak test and/or
  a controlled test that simulates a reused PID through the sampler boundary,
  plus periodic real-system verification.
- Performance regression guards for `sample()` time and diff payload size.
- A check that a second subscriber/window is either supported or rejected
  clearly (currently the last channel wins).

### R8 — Future capabilities (do not build in Phase 1 without approval)

- ETW / event-based tracking for short-lived processes and true creation
  events (would replace PPID inference with observed creation where available).
- Command line via documented best-effort path, modules, services and network
  endpoints — each needs its own feasibility spike, access review and tests.
- Optional elevation path for users who want full coverage; non-elevated
  remains the default.

## 3. Suggested ADR updates (wording only; not applied to historical docs)

- **ADR-016 (caps)**: add "caps are enforced in core; `build_roadmap` never
  exceeds `maxTotalNodes`; overflow is reported in `limits`; tests cover caps."
- **ADR-017 (IPC)**: add "one channel per window; resubscribe replaces the
  channel; seq gap triggers a full snapshot resync; empty capability permission
  list verified with Tauri 2.13."
- **New ADR (frontend update strategy)**: topology updates rebuild the graph;
  value updates go through a path that does not re-render the full process list
  (see R1).
- **New ADR (identity for restricted processes)**: `creation_time_ms = None`
  means unverified identity; see R3.
- **New ADR (relationship `unavailable`)**: keep or remove; see R4.
