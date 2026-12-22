# ProcessLens — Testing Strategy

> **Status:** Phase 0 draft. No tests exist yet. Targets below become CI gates from Phase 1.

## 1. Goals

1. Protect the trust promise: no guess is shown as a fact; no unavailable state is shown as zero or "none".
2. Protect PID-reuse and process-exit correctness — the highest-risk logic.
3. Keep resource use within budgets.
4. Catch Windows-version and privilege differences before users do.
5. Keep tests fast and runnable by contributors; core tests must run on Linux/macOS CI too (no Windows needed).

## 2. Test pyramid and ownership

| Level | Scope | Tool | Where it runs |
|---|---|---|---|
| Unit (core) | Identity, availability, confidence rules, tree building, roadmap model + layout, diffing | `cargo test` | Any OS (CI matrix) |
| Unit (adapter) | DTO validation, cache keys, redaction, capability config | `cargo test` | Any OS |
| Fixture/integration (core+platform mock) | Scripted process scenarios (start/exit/reuse/denied) through `MockInspector` → roadmap output | `cargo test` + snapshot files | Any OS |
| Windows adapter integration | Real API calls against real processes (`QueryFullProcessImageNameW`, class 60, modules, TCP table, SCM, `WinVerifyTrust`) | `cargo test --features windows-integration` | Windows CI runner / VM |
| UI component tests | Store logic, diff application, formatting, list view rendering, keyboard handlers | Vitest + Testing Library (Svelte) | Any OS (headless) |
| End-to-end / manual | Real app installed, packaged, WebView2, themes, accessibility, network check | Manual checklist + optional WebDriver (tauri-driver) smoke test | Windows VM matrix |
| Performance | Sampling cost, memory, roadmap model/layout time, roadmap open latency | Criterion benches (core) + manual measurement script | Windows runner + dev machine |

## 3. Unit test plan — `processlens-core`

### 3.1 Identity
- Same PID + same creation time → same key.
- Same PID + different creation time → different processes; no accidental merge.
- Key ordering/hashing stable for serialization.

### 3.2 Availability and confidence (property tests)
- Any `Field` is either `Available` or `Unavailable(reason)`; serialization round-trip preserves variant and reason.
- Every `Inferred` has a non-empty `InferenceReason`; every `Unavailable` has a non-empty reason; evidence always has source + timestamp.
- Confidence classification table tests (each row in `PROCESS_ROADMAP_SPEC.md` §5):
  - live parent, earlier creation → Confirmed
  - parent missing → Inferred(ParentExited)
  - parent created later → Inferred(PidReused), **no edge** to newer process
  - near-equal timestamps → Inferred(TimestampsTooClose)
  - missing module access → Unavailable(AccessDenied)
  - system call failure → Unavailable(OsError(code))

### 3.3 Tree builder
- Normal chain A→B→C builds correct parent/child links.
- Orphans grouped under "Parent exited or unknown".
- Cycle input (A→B→A, self-parent) terminates; link labeled inferred; no panic.
- Depth limit respected for ancestor chain.
- Determinism: same input order-independent output sorted by stable key.

### 3.4 Diff engine
- Added, removed, changed rows computed by `ProcessKey`; PID reuse appears as remove+add, not change.
- Selection pin triggers when selected key is removed; pinned data is frozen.
- No diff entry when values unchanged (prevents UI churn).

### 3.5 Roadmap model and layout
- Region assignment for every relation type.
- Correct group counts, overflow counters (+N more), truncation flags.
- Deterministic layout: same model → same coordinates; adding a child does not move existing nodes.
- Live update changes labels/state only, never positions.
- Exited child keeps position, state becomes exited.
- Large inputs: 1,234 modules → 20 visible + counts; 250 children → 12 visible + counts.
- The accessible list model contains the same relationship set as the map model.

### 3.6 Export and redaction
- Export with "hide sensitive values" replaces command lines and user names.
- Redaction helper removes command lines/users from logs.

## 4. Fixtures and scenarios

Fixtures live in `crates/platform/tests/fixtures/*.json` (or `.ron`). Each scenario is a sequence of snapshots + per-process detail responses:

| Fixture | Simulates |
|---|---|
| `simple_tree` | explorer → pwsh → git, all fields available |
| `parent_exited` | child alive, parent PID absent |
| `pid_reused` | parent PID now belongs to newer process (creation later) |
| `protected_process` | identity available, modules/command line AccessDenied/ProtectedProcess |
| `exited_focus` | focus exits after Roadmap open → pinned snapshot |
| `svchost_multi_service` | one PID hosting 8 services |
| `chromium_modules` | 1,234 modules, 40 children, 300 endpoints |
| `all_unavailable` | only baseline fields; every region unavailable with different reasons |
| `nothing_observed` | calls succeed, zero children/modules/endpoints/services |
| `clock_skew` | parent/child creation times too close |

Windows integration tests create real helper processes (a tiny test helper binary that spawns children, holds a TCP listener, loads a DLL, exits on command) and assert:
- child parent link confirmed; listener endpoint maps to helper PID; published events visible.
- after helper parent exits, child link becomes inferred (parent exited).
- non-admin run gets `Unavailable(AccessDenied)` for an elevated helper's details without panic.
- publisher check returns known signer for a system signed binary (e.g., `notepad.exe`) and unsigned/invalid for a test-built unsigned binary.

## 5. UI tests

- Store: apply tick diff → visible rows correct; selection pin state; filter/search composition; sort stability while rows change.
- Text rendering: a process named `<img src=x onerror=alert(1)>` appears literally as text; no script execution; no HTML injection (tests with several payload shapes in names, paths, command lines, signs).
- Roadmap view: elements created from model; focus change updates breadcrumb; recenter/back; list view has matching counts; legend present; keyboard focus order.
- Accessibility checks: automated (axe-core in Vitest/jsdom for list view and panels), manual screenshots/contrast for map.
- Do not test third-party Cytoscape internals; test our mapping (model → elements/style classes).

## 6. Performance testing

Benchmarks (Criterion) in `core` and a measurement checklist in the app:

| Measurement | Method | Budget |
|---|---|---|
| Tree build + diff for 1,000 processes | Criterion, synthetic core data | < 10 ms per tick |
| Roadmap model + layout (500 nodes) | Criterion | < 50 ms |
| Process table sampling (real Windows, 500–1,000 procs) | Instrumented timer in debug log; median over 60 ticks | ≤ 50 ms median (NFR-104) |
| App idle CPU at 1 Hz | Windows Performance Monitor / Task Manager, 5-minute idle | ≤ 1% avg of one core |
| App memory (with Roadmap open) | Task Manager (private working set for process tree), 5-minute idle | ≤ 200 MB typical / ≤ 300 MB limit |
| Cold start | Timer from launch to Explorer interactive | ≤ 2 s |
| Roadmap open latency (typical / large) | Instrumented event | ≤ 300 ms / ≤ 1 s |

Also verify: module/publisher calls happen only on demand (count API calls in a debug mode); no network sockets appear for the ProcessLens process tree during a 10-minute session.

## 7. Platform and environment matrix

| Dimension | Values |
|---|---|
| Windows | Windows 11 24H2/25H2 (latest), Windows 10 22H2 (minimum supported) |
| Architecture | x64 (MVP); arm64 later (evaluate) |
| Privilege | Standard user (primary), elevated user (test for wider results, no crashes), other user's processes |
| Runtime | WebView2 Evergreen present; WebView2 missing (installer behavior test) |
| Display | 1024×720, 1920×1080 @100%, 4K @150–200%, dark + light, high contrast |
| Locale | en-US; one non-English locale for long strings (e.g., de-DE) |
| Network | Offline environment (app must fully work) |
| Machine states | Idle, 500+ processes, many Chromium processes, after sleep/resume, after monitor off/on |

CI: GitHub Actions — Linux job for core/platform-mock tests + frontend tests; Windows job for full build, Windows integration tests (non-admin), packaged build smoke test (optional tauri-driver).

## 8. Manual QA checklist (each release)

- [ ] Explorer: search, filters, sort, tree mode, pause/resume, interval change, empty results.
- [ ] Selection survives ticks; exiting selected process becomes pinned snapshot.
- [ ] Roadmap: open from Explorer; every region; recenter and back; breadcrumb; legend; filters; search; list view.
- [ ] Inferred link for a process whose parent exited (e.g., launch `cmd /c start` then close cmd; or use fixture/helper).
- [ ] PID reuse fixture is never shown as a live parent.
- [ ] Protected/System process: reasons visible, no crash, no blank panes.
- [ ] Process named with HTML-like text renders literally.
- [ ] Exited focus: historical banner, frozen values.
- [ ] Keyboard-only run of: find top CPU process → open Roadmap → recenter on child → why-popover → back.
- [ ] Narrator pass on Explorer, details, Roadmap list view.
- [ ] Contrast check dark/light; non-color state check.
- [ ] Network monitor check: zero outbound connections during 10-minute session.
- [ ] Process Monitor check: no writes outside config/export paths; no registry Run keys; no scheduled tasks; no services.
- [ ] Closing window ends all ProcessLens processes (including WebView2 children).
- [ ] Installer: WebView2 bootstrapper path; uninstall leaves no data except user-created exports.

## 9. CI and quality gates (from Phase 1)

- `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` (workspace), `cargo deny check`, `cargo audit`.
- Frontend: `tsc --noEmit`, `eslint`, `vitest run`, build.
- Protected branches: no direct push after v0.1 public; PR review by owner or second contributor.
- Release gate: manual QA checklist signed off; performance numbers recorded in release notes; no new capabilities unless documented.

## 10. What we will not test (and why)

- Exact equality with Task Manager CPU numbers (different counter basis; documented).
- Guaranteed results on every Windows build for undocumented class 60 (tested on supported builds; failure path tested).
- Malware behavior, kernel-mode attacks, driver testing.
- 32-bit Windows builds (not supported).
