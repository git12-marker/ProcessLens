# Phase 1.1 — Known Limitations

This list records limits found in the spike. "Not exercised" means the code
exists and type-checks but was not demonstrated live.

## 1. Data and native layer

1. **No elevation.** In a normal user session about half of the processes
   (135 of 274 in the benchmark) cannot be opened with
   `PROCESS_QUERY_LIMITED_INFORMATION`. Their creation time, path, memory and
   CPU are `unavailable(accessDenied)`. Only PID, reported PPID, name and
   thread count come from Tool Help.
2. **Unknown identity for inaccessible processes.** Without a creation time,
   identity falls back to `pid:unknown`. PID reuse cannot be detected for such
   processes, and two different inaccessible processes that reuse the same PID
   would map to the same key across snapshots. Links to them are always
   `inferred(timestamps_unavailable)`, never reported.
3. **Short-lived processes can be missed.** Sampling is periodic; there is no
   ETW or kernel event stream. Processes that start and exit between two ticks
   never appear. The UI states this in every roadmap's limits list.
4. **No history before start.** Only snapshots observed since the app started
   exist. Missing parents are therefore common and partly an artefact of when
   monitoring began.
5. **Reported PPID is not proof of the creator.** A creator can set a different
   parent process. The UI says "Reported by Windows" and explains this in every
   evidence note.
6. **1000 ms timestamp tolerance.** Processes created within 1000 ms of their
   reported parent are classified `inferred(timestamps_too_close)`, even if the
   link is real. This occurred live for `conhost.exe` under `PING.EXE`
   (21 ms).
7. **Reported PPID can point to a reused PID.** Handled by the `pid_reused`
   rule, but **not observed live** during the session; validated by fixtures
   and unit tests only.
8. **Partial data in the details panel.** Access-denied processes show
   `unavailable` reasons, not values. The panel was not opened on a real
   access-denied process during the live session; the presentation logic is
   covered by the `inaccessible` fixture test.
9. **No command line, signature, modules, services, handles or network data.**
   Out of scope for this spike; no such edges are drawn.
10. **CPU is a share of all logical CPUs** (0–100 %), not per-core, and is
    `awaitingNextSample` on a process's first observation.
11. **Memory and CPU are point samples** at the tick; spikes between ticks are
    not visible.

## 2. Relationship engine and UI

12. **"Unavailable" relationship state is never produced.** The enum and edge
    style exist, but the current rules emit only `reported_by_windows` and
    `inferred`. If the product needs a third state, its rules must be defined.
13. **One focus, limited depth.** The roadmap shows only the origin chain
    (up to 5 by default, max 8), direct children (up to 12, max 24), and
    grandchildren (up to 6 per child, max 12; total nodes 60, max 120), plus
    ghost placeholders for missing parents. Deeper descendants and siblings of
    ancestors are not shown.
14. **Sibling order is creation-time order**, not execution order or importance.
15. **Exited focus keeps a stale graph.** When the focus exits, the last
    roadmap stays visible (marked as such) until another process is picked. It
    is not live data anymore.
16. **Manual resync is the only refresh control besides picking a process.**
    There is no automatic retry/backoff UX beyond the resync trigger.
17. **Dense graphs are small at auto-fit.** A 26-node explorer roadmap fits the
    window with small labels; users must zoom or collapse branches.
18. **UI interactions not individually exercised:** wheel zoom, drag panning,
    click-background-to-clear, "Make focus" button, single-branch collapse via
    the details button on the final build.

## 3. Tauri / IPC

19. **One channel only.** The backend stores a single channel; a second window
    or subscriber would replace the first. The spike is single-window.
20. **Sequence-gap recovery was not triggered live.** The gap check and resync
    exist and the manual resync path was verified, but no real gap occurred
    (0 gaps).
21. **`invalid_interval`, channel send failure, and backend sample error
    display were not exercised.** Only `focus_not_found` error propagation was
    verified live.
22. **No backpressure control.** If the UI cannot keep up, messages queue in
    the channel/webview event loop; only the 89 ms latency sample at 250 ms
    hints at this possibility.
23. **Payload still contains full records for changed rows.** A typical diff is
    ~10 KB; the first diff is 108 KB because all rows are added.
24. **Gap-prone on the very first tick after subscription** if the sampler is
    running: the frontend handles this as a gap → resync; not observed in the
    session.
25. **No CSP violation reporting test.** The CSP is enforced and the app works
    under it, but no negative test (e.g. injecting an external script) was run
    to prove blocking behaviour; no devtools console check was done.

## 4. Security / product restrictions

26. **No write operations at all**, so the UI has no process control features.
27. **No admin features, no service, no updater, no installer**
    (`bundle.active: false`).
28. **Placeholder app icon** generated for the spike; not a product asset.
29. **`style-src 'unsafe-inline'` is allowed** in the CSP because Cytoscape and
    Svelte use inline styles. Scripts remain `'self'` only.

## 5. Build, test and measurement coverage

30. **No automated UI/integration tests.** The Tauri app and Svelte UI were
    exercised manually through desktop input and accessibility reads. There is
    no end-to-end test harness (WebDriver etc.).
31. **No tests for the Tauri command layer as code** (only live verification).
32. **No soak/long-duration test.** Memory growth over hours and behaviour after
    thousands of ticks were not measured.
33. **Only one machine and one Windows build** (Windows 11 Home 10.0.26300,
    Intel N150, 4 logical CPUs). Windows 10 and other hardware are untested.
34. **Performance numbers are single-run 30 s observations**, not a
    distribution; the machine was not idle (background apps running).
35. **Vite dev mode (`tauri dev`) was not exercised**; only the embedded release
    build was run.
36. **`cargo clippy` / `cargo fmt` were not run** because the minimal Rust
    profile installed for the spike does not include those components. All
    code compiles without warnings in the checked configurations.
37. **An automatic resync loop is possible in theory** if gaps recur faster
    than a snapshot + resubscribe completes; not observed.
38. **A live PID-reuse event was not captured.** Fixtures and unit tests cover
    the logic; a live or long-running reuse test belongs in Phase 1.
