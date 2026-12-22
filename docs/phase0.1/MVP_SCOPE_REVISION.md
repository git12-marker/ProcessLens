# ProcessLens — MVP Scope Revision (Phase 0.1)

> **Purpose:** Reduce the MVP to the smallest release that delivers the ProcessLens identity, and replace the optimistic Phase 0 estimate with an hours-based one.
> Markers: **[V]** verified fact; **[A]** estimate/assumption. Phase 0 requirement IDs (FR-xxx, NFR-xxx) still apply unless changed here.

## 1. What "MVP identity" means

A release is a real ProcessLens MVP if a non-admin user on Windows 10/11 can:

1. Open the app and see live processes, find one (search/sort), and understand its parent, children, and resource use.
2. Open the **Process Roadmap** for a process and see its origin, children, and dependencies as an interactive map.
3. Trust what they see: every relationship shows confirmed/inferred/not visible with a reason and a "Why is this here?" explanation.
4. Do all of this with no account, no network requests, no telemetry, and no administrator rights.

Everything that does not serve 1–4 is not Tier 1.

## 2. Tier 1 — Essential MVP (v0.1.0)

### 2.1 Process Explorer (read-only)

| Included | Detail |
|---|---|
| Live process table | Columns: **Name, PID, PPID, CPU %, Memory (private working set), Start time**. Virtualized; updates ≤ 1 Hz via compact diffs. |
| Search | Name, PID, executable path (path from details cache/snapshot; command line search is Tier 2). Case-insensitive, live filter. |
| Sort | Any column; default CPU descending; stable while values change. |
| Tree mode toggle | Confirmed/reported-parent hierarchy; orphan group "Parent exited or unknown". |
| Monitoring controls | Pause/resume; interval 0.5/1/2/5 s/manual; state visible in header/status bar. |
| Selection pin | Exited selected process becomes a pinned snapshot "Exited at hh:mm:ss"; no live values continue. |
| Details panel (right side of Explorer) | Quick facts only: identity, status (running/exited), user, path, command line (best effort), reported parent + confidence + why, elevation level if readable, **Sign/Verify button** with result, memory numbers with tooltips. Plus **[Open Roadmap]** button. Module/network/service tables live in the Roadmap side panel, not duplicated here. |
| CPU definition | `100 × ΔCPU time / (Δwall × logical CPUs)`; tooltip explains it. |

| Removed or deferred from v0.1 | To |
|---|---|
| Status column (unreliable without extra undocumented data; sysinfo-like "Running" noise) | Tier 2+ (only if a documented method is chosen) |
| Publisher column in the table (per-row signature checks) | Tier 2 (table column + cache) |
| Column chooser, optional columns | Tier 2 |
| Filters menu (publisher/service/network/user/children) | Tier 2 |
| Export JSON/CSV | Tier 2 |
| Command palette (Ctrl+K) | Tier 2 |
| New/exited row event list | Tier 2 |
| Session sparklines | Tier 2 |

### 2.2 Process Roadmap (v0.1 design per `PROCESS_ROADMAP_REFINEMENT.md`)

| Included | Detail |
|---|---|
| Focus card | Name, PID, user, start time, live CPU/memory badge, state (Live/Paused/Historical). |
| Origin region | Reporter ancestor chain (depth default 5, extend one level, max 32); parent-exited and PID-reused ghost nodes (inferred); launch facts: exe path, command line (best effort), user, start time, elevation (if readable). |
| Launch facts: signature | Embedded Authenticode status + signer (best effort) + file metadata `CompanyName` shown separately; offline/cache-only; honest labels. |
| Children region | Up to 8 reported children; "+N more" opens full list in side panel; live badge; exited child style; child links marked reported/inferred. |
| Resource hubs | Modules, Network, Services hubs with counts + "checked at" + state (observed / none observed / not visible). Expand to ≤12 items on canvas; full searchable lists in side panel. |
| Confidence + evidence | Every node/edge has "Why is this here?" (state, reason, source API, time, limit). |
| Interactions | Click select; recenter on process nodes; Back + breadcrumb; pan/zoom/fit/center; hub expand/collapse; node search with reveal from hidden hubs; relation-type filter checkboxes; refresh details; list-view toggle. |
| Journey states | Live, paused, pinned/historical focus, loading, access denied/protected, none observed, filter-hidden, large lists, process exits while open. |
| Accessible companion | List view (semantic HTML) mirrors the map; keyboard model; automatic a11y checks on list/panel; manual Narrator pass. |
| Limits shown | "Processes observed since monitoring started (hh:mm:ss)"; no history; file handles/activity not collected in this version. |
| Map scale | ≤ ~18 visible nodes default, ≤ ~30 with expanded hub; no force layout; nodes do not move on live updates. |

### 2.3 Cross-cutting Tier 1

- App shell with two views (Explorer, Roadmap) and status bar (Live state, process count, "Standard user — read-only", "No network requests").
- Dark / light / system themes; compact density; reduced-motion respected.
- Settings: theme, refresh interval, ancestor depth, "Hide sensitive values" toggle (masks command line, user names, paths in UI; stored locally).
- Minimal glossary (PID, PPID, PID reuse, module/DLL, working set, service host, endpoint, signature, protected process, elevation, snapshot, inferred/not visible).
- Core keyboard shortcuts (search, pause Ctrl+R, open Roadmap Ctrl+Enter, back Esc, why `W`, list view, `/` search).
- Packaging: NSIS installer (`v0.1.0`, x64), WebView2 bootstrapper embedded; build docs; LICENSE + SECURITY.md + README from approved draft; privacy statement.
- Tests/CI per `TESTING_STRATEGY.md` adapted to the revised scope; performance measurements recorded.

### 2.4 Tier 1 requirement mapping (revised)

| Phase 0 ID | Tier 1 status |
|---|---|
| FR-101 | Included, columns revised (no Status/Publisher) |
| FR-102 | Included; command-line search deferred to Tier 2 |
| FR-103 | **Tier 2** (filters menu) |
| FR-104, FR-105, FR-106 | Included |
| FR-107 | Included, scope reduced to quick facts + verify button |
| FR-108, FR-109 | Included |
| FR-110, FR-111, FR-112 | **Tier 2** |
| FR-201 to FR-207 | Included with hub design; FR-204/205/206 as hubs; FR-207 embedded only |
| FR-208, FR-209 | **Tier 3** |
| FR-210 to FR-215 | Included |
| FR-301 | Included (no state-changing actions) |
| FR-302, FR-303, FR-405 | **Tier 3** |
| FR-401, FR-402, FR-403 | Included |
| FR-404 | **Tier 2** |
| FR-501, FR-502, FR-503 | Included |
| NFR-101 to NFR-107 | Included; budgets confirmed below |
| NFR-201 to NFR-210 | Included; NFR-203 wording corrected |
| NFR-301 to NFR-307 | Included (list view mandatory) |
| NFR-401 to NFR-405 | Included |
| NFR-501 to NFR-504 | Included |

### 2.5 Tier 1 performance budgets (re-verified)

| Budget | Target | How verified |
|---|---|---|
| Idle CPU, Explorer only, 1 Hz, 500–1,000 processes | ≤ 1% of one logical core average over 5 min | Manual measurement script; recorded in release notes |
| Memory (app + WebView2) | ≤ 200 MB typical; ≤ 300 MB with Roadmap open | Task Manager private working set of process tree |
| Cold start to interactive table | ≤ 2.5 s (was 2 s; WebView2 first paint varies) [A] | Timed script, 5 runs median |
| Baseline sampling, 1,000 processes | ≤ 50 ms median per tick | Instrumented timer |
| Tick IPC payload | ≤ 25 KB typical, ≤ 64 KB p95 | Log sizes in debug mode |
| Roadmap open (semantic model + canvas first paint) | ≤ 500 ms typical; details ≤ 1.5 s | Instrumented timings |
| Roadmap large lists | 1,234 modules / 300 endpoints render in side panel without jank (virtualized) | Fixture benchmark |

## 3. Tier 2 — Post-MVP improvements (v0.2, ~120–180 h / 7–10 weeks part-time)

| Item | Why not Tier 1 | Rough effort |
|---|---|---|
| Filters menu (signed/unsigned/unknown, has network endpoints, hosts services, user, elevated) | Needs per-row signature cache or extra table joins; not needed to prove the identity | 16 h |
| Export JSON/CSV with sensitive-field warning + "hide values" | Nice for reports; not core | 16 h |
| Command palette (Ctrl+K) | Convenience | 10 h |
| Publisher column in table + background signature cache | Cost and failure noise in the live table | 10 h |
| Catalog signature verification for system files | Extra API path (CryptCATAdmin + WTD_CHOICE_CATALOG); embedded-only is honest for v0.1 | 24 h |
| Command-line "Try supported method (slower)" WMI button | WMI latency and COM code; class 60 covers most same-user processes | 12 h |
| Activity sparkline in details (in-memory since selection) | Polish; uses data already sampled | 12 h |
| Column chooser, copy cell/row, optional columns | Polish | 10 h |
| Shared-module view (which processes map the same DLL path) | Requires system-wide module scan; separate design | 20 h |
| "Clear local data" + richer glossary entries | Polish | 8 h |
| Suspended-process state (only if a documented reliable method is found) | Needs separate API validation | 12 h |
| Search in command lines | Depends on command-line coverage | 6 h |

## 4. Tier 3 — Advanced (separate approvals; not committed by any v0.1 date)

| Item | Why advanced | Rough effort |
|---|---|---|
| Opt-in elevated mode (restart as administrator, badged, read-only) | Security boundary, UI/IPC design, new ADR and threat-model update | 20–30 h for the mode alone + testing |
| ETW live activity (`Microsoft-Windows-Kernel-Process`, events 1/2/5/6) | Needs elevation; event IDs vary by build; session lifecycle; only forward-looking | 60–90 h together with elevated mode |
| Targeted file-lock lookup (Restart Manager) | New flow; needs file picker and explanation; limited answers | 24–40 h |
| System-wide handle table | Undocumented layout + admin; high risk | Not scheduled until proven stable |
| Process actions (terminate/tree, suspend, priority) — separate module, off by default | Destructive; confirmation UX; security review; threat model | 60–90 h |
| Session timeline / opt-in recording | Storage design, privacy review, UI | 80–120 h |
| Linux backend | `/proc`, cgroups, systemd/D-Bus; new platform crate | 120–200 h |
| Signed auto-update | Key management, release process, network feature (owner decision Q4) | 20–40 h |

## 5. Revised time estimate

### 5.1 Assumptions
- One developer; ~18 h/week part-time (or ~35 h/week full-time). Solo, no separate designer.
- Developer knows Rust and TypeScript; has basic Windows knowledge but will learn the specific APIs.
- No code signing setup, no store listing, no localization, no CI hardware beyond GitHub-hosted runners.
- Estimates include unit/integration tests, documentation notes, and release prep — not perfectionism.
- Range reflects normal uncertainty (±20%). Windows API edge cases are the main unknown.
- Not included: owner review time, design asset production, legal/trademark work.

### 5.2 Phase 1 — Foundation and Explorer alpha

| Milestone | Content | Hours |
|---|---|---|
| M1.1 | Workspace (core/windows/app), Tauri 2 + Svelte 5 + TS + Vite, CSP with IPC source, CI (fmt, clippy, test, deny/audit, frontend), NSIS packaging spike | 16 |
| M1.2 | `processlens-core`: ProcessKey, Field, Confidence/UnavailableReason, Evidence, tree rules (reported parent, orphan, PID reuse, cycles), diff engine; unit tests | 24 |
| M1.3 | `processlens-windows`: native baseline (Tool Help, GetProcessTimes, GetProcessMemoryInfo EX2, QueryFullProcessImageNameW), error mapping, command line adapter (best effort), MockInspector + fixtures | 32 |
| M1.4 | App: sampling thread, Channel tick diffs, commands (snapshot, detail shell, settings), selection pin | 16 |
| M1.5 | Explorer UI: virtual table, search, sort, tree mode, pause/interval, pinned exit row/panel, 1,000-row synthetic test | 40 |
| M1.6 | App shell, status bar, themes, settings (theme/interval/depth/hide values), glossary, details quick-facts + Verify button, core shortcuts | 24 |
| M1.7 | Tests, performance measurements (CPU, memory, start, tick), a11y basic pass, alpha packaging, docs | 20 |
| **Total Phase 1** | **Explorer alpha** | **172 h (range 150–200)** |

### 5.3 Phase 2 — Roadmap MVP

| Milestone | Content | Hours |
|---|---|---|
| M2.0 | API spike: offline WinVerifyTrust + signer extraction, class 60 access test, module enumeration rights test, SCM non-admin test; record results | 8 |
| M2.1 | Detail adapters: origin/user/elevation, modules (+ Tool Help fallback), TCP/UDP owner tables, SCM services, embedded signature + metadata; caching; `Field<T>` mapping; fixtures | 36 |
| M2.2 | Core confidence rules (reported parent, PID reuse, child), roadmap semantic model with regions/hubs/counts/overflow/checked-at; snapshot tests | 20 |
| M2.3 | UI: pure TS layout + tests; Cytoscape rendering/styles; focus card + launch facts card | 36 |
| M2.4 | Interactions: recenter/back/breadcrumb, pan/zoom/fit, hub expand, node search with reveal, relation filters, why-panel | 20 |
| M2.5 | Side panel with full virtualized lists (modules/network/services), node facts, evidence; pin | 20 |
| M2.6 | Accessible list view, keyboard focus model, automated a11y checks, Narrator pass | 16 |
| M2.7 | Live/paused/pinned/error/empty states; large fixtures (1,234 modules, 300 endpoints, 250 children); benchmark; VM matrix QA; docs; release prep | 24 |
| **Total Phase 2** | **Roadmap MVP** | **180 h (range 155–205)** |

### 5.4 Total and schedule

| Measure | Phase 0 estimate | Phase 0.1 revised |
|---|---|---|
| Tier 1 total effort | Not quantified; "9–13 weeks" | **~350 h (range 305–405 h)** |
| Part-time at ~18 h/week | 9–13 weeks | **17–23 weeks** |
| Full-time at ~35 h/week | — | **9–12 weeks** |
| First usable build (Explorer alpha) | Not defined | **~150–200 h → 8–11 weeks part-time** |
| Roadmap MVP (v0.1.0) | 9–13 weeks | **17–23 weeks part-time** from Phase 1 start |

**Why the old estimate was too low:** it did not budget for the native baseline's error mapping, CSP/IPC integration, the accessibility list view, signature/catalog edge cases, VM QA, packaging, or documentation. Phase 0 also included filters, export, command palette, and a Publisher column that are now Tier 2.

### 5.5 Lean cut option (if 17–23 weeks is too long)

Move these from Tier 1 to Tier 2: **Services hub (6–8 h), signature/publisher (12–16 h), relation-type filters (4 h), map node search (6 h), "Hide sensitive values" toggle (4 h)** → saves ~32–38 h, still ~300–360 h (15–20 weeks part-time). Not recommended to drop the companion list view, the pinned exit state, or the parent/PID-reuse rules — they protect trust. Even leaner options (dropping Roadmap network endpoints, or Go to a single-column map) would weaken the product identity and need owner sign-off.

## 6. Scope-change rules

- A feature enters Tier 1 only if removing it breaks the four identity points in §1, or it is a privacy/trust requirement.
- Every new request after Phase 1 starts needs an ADR in `DECISIONS.md` (or a new `phase0.1`-style record) and an estimate delta.
- Tier 3 features never ship in the same release as their enabling privilege change (elevation, actions) unless the owner explicitly approves both.

## 7. Definition of done for v0.1.0

- All Tier 1 items above exist and pass the revised acceptance criteria in `PROCESS_ROADMAP_REFINEMENT.md` §7 and `REVISED_ROADMAP.md` §3.
- Performance budgets measured and recorded; at least one 2-hour soak test.
- Network-request check passes (app makes no requests; signature checks cache-only).
- No admin request; no action/termination code path compiled or reachable.
- Tests green on CI (Linux core/frontend, Windows integration).
- README, privacy statement, glossary, limitations section, LICENSE (owner-approved), SECURITY.md, build instructions published.
- Known limitations written down: parent exited/PID reuse, spoofable parent, class 60 command line, embedded-only signatures, protected/elevated access, sampling gaps, no history.

## 8. Dependencies between tiers

- Tier 2 "Publisher column + filters" depends on the Tier 1 signature cache and metadata code.
- Tier 2 catalog signatures depend on M2.0 findings and proof that embedded-only causes confusion.
- Tier 3 elevated mode/ETW must follow the security review + new ADR; ETW benefits from the Tier 1 confidence/evidence model without changing it.
- Tier 3 actions depend on a separate security design and owner decision (Q3).
- Linux depends only on the `SystemInspector` trait and core model stability; it does not block Tier 2 items.

## 9. Risks to the estimate

| Risk | Effect | Mitigation |
|---|---|---|
| Windows API edge cases (access bits, signature helpers) | +10–20% on M2.1 | M2.0 spike first; fixtures; accept "best effort" labels |
| Tauri/WebView2 frictions (CSP, IPC, packaging) | +1–2 weeks | M1.1 spike runs before UI work |
| Accessibility/list-view underestimation | +1 week | Build list view from the same model; no parallel data path |
| Solo developer interruptions | Calendar stretch | Phase 1 ends in a usable alpha; cut line fixed |
| Scope creep from "just one more column" | High | §6 rule; ADR required |
| Performance not meeting budgets | +1 week tuning | Measure in M1.7 before Roadmap UI work |

## 10. Verdict on solo-developer feasibility

**Feasible, with a realistic 17–23 week part-time range for v0.1.0.** The range is honest, not padded: the risky and time-consuming parts are Windows access/signature edge cases and the accessible map/list UI. The reduced Tier 1 (no filters, export, palette, catalog signatures, file handles, ETW, elevation, actions) removes the features that usually make a solo project stall. The first usable Explorer build arrives at about 8–11 weeks part-time, which gives early feedback before the Roadmap work.
