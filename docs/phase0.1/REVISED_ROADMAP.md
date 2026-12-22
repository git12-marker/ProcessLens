# ProcessLens — Revised Development Roadmap (Phase 0.1)

> **Status:** Phase 0.1 proposal. Phase 1 starts only after owner approval (see `DECISION_CHANGELOG.md` Part F).
> Estimates: solo developer, ~18 h/week part-time (or ~35 h/week full-time), hours-based; ranges are ±20%. No dates — only sequence, effort, and exit criteria.

## 1. Phase overview (revised)

| Phase | Name | Output | Effort | Calendar (part-time ~18 h/wk) |
|---|---|---|---|---|
| 0 | Planning | Phase 0 package | done | — |
| 0.1 | Review and refinement | This package; owner decisions | done (pending approval) | — |
| 1 | Foundation | Explorer alpha (v0.1.0-alpha) | 150–200 h | 8–11 weeks |
| 2 | Roadmap MVP | v0.1.0 | 155–205 h | 9–12 weeks |
| 3 | Trust and everyday polish | v0.2.0 (Tier 2) | 120–180 h | 7–10 weeks |
| 4 | Privileged and advanced features | Tier 3 items, each with its own ADR and release | separate estimates | not committed |
| 5 | Linux research | Prototype backend | 120–200 h (research first) | not committed |

**Tier 1 total (Phases 1 + 2): 305–405 h ≈ 17–23 weeks part-time or 9–12 weeks full-time.** Compare Phase 0: 9–13 weeks part-time (unquantified, optimistic — see `MVP_SCOPE_REVISION.md` §5.4).

## 2. Phase 0.1 — Review and refinement (this phase)

**Output:** `phase0.1/` package (10 files). Phase 0 files unchanged. No code, no dependencies.

**Exit criteria:**
- Owner approves or rejects ADR-014…ADR-023 (`DECISION_CHANGELOG.md`).
- Owner answers Q1 (name), Q2 (license), Q11 (frontend), Q15–Q23 (new).
- Phase 1 start approved.

## 3. Phase 1 — Foundation and Explorer (v0.1.0-alpha)

**Goal:** a non-admin, read-only, no-network Explorer that is useful on its own and validates the riskiest plumbing.

| Milestone | Content | Effort | Exit criteria |
|---|---|---|---|
| M1.1 Workspace + shell spike | Cargo workspace (core/windows/app), Tauri 2 + Svelte 5 + TS + Vite, CSP with IPC source, capability config (no plugins, `withGlobalTauri:false`), build-manifest command allow-list, CI (fmt, clippy, test, cargo-deny/audit, npm ci, tsc, eslint), NSIS packaging spike | 16 h | `cargo test` + frontend build on Linux CI; Windows build runs with enforced CSP; one IPC command + Channel message work; installer installs on clean Win11 VM |
| M1.2 Core domain | ProcessKey, Field/Confidence/UnavailableReason/Evidence, reported-parent + orphan + PID-reuse + cycle rules, diff engine, fixtures loader + MockInspector | 24 h | Unit tests for all parent/PID-reuse cases; diff tests; no Windows dependency; tests pass on Linux |
| M1.3 Windows baseline | Tool Help enumeration; per-PID limited handle for `GetProcessTimes`, `GetProcessMemoryInfo` EX2, `QueryFullProcessImageNameW`; CPU delta formula; error mapping; class 60 adapter behind flag; handle-mask recording | 32 h | Integration tests on Windows: own processes list/CPU/memory/path; denied process shows Unavailable not crash; handle mask log shows only limited-info on tick; benchmark ≥ 1,000 processes ≤ 50 ms median (measure and record) |
| M1.4 Sampler + IPC | Sampler thread with timer/pause/stop; TickDiff over Channel; snapshot command; selection pin; settings JSON | 16 h | 1 Hz stream ordered; pause stops sampling (measure zero reads while paused); close ends thread; 1,000-row synthetic diff apply < 16 ms |
| M1.5 Explorer UI | Virtualized table (6 columns), search (name/PID/path), sort (stable), tree mode + orphan group, pause/interval controls, pinned exit state, empty/error states | 40 h | Keyboard-only flow works; 1,000 rows scroll smoothly; PID-reuse fixture never shown as parent; exited selection freezes with timestamp |
| M1.6 Shell + details + polish | Two-view shell, status bar, dark/light/system themes, settings, hide-sensitive-values toggle, details quick-facts + Verify button + evidence popover, minimal glossary, shortcuts, first-run hint | 24 h | Hidden values mask in UI; Verify shows all six signature states from fixtures (incl. offline-cache error); contrast passes AA in both themes |
| M1.7 Hardening + alpha | Performance measurements (idle CPU, memory, cold start, tick payload), a11y checks, outbound-block network test (Explorer), alpha packaging, build instructions | 20 h | Budgets met or deviations recorded; zero outbound attempts; alpha installer ready |

**Total: 172 h (range 150–200 h).**

**Out of scope for Phase 1:** Roadmap view, modules/network/services/signature implementation (only the shell/baseline), filters, export, palette, elevation, actions, history.

**Risks specific to Phase 1:** per-PID handle cost at 1,000 processes (measure early in M1.3; fallback: open handles once per sampling pass is already the design, or reduce columns refreshed per tick — start time/path are cached); Tauri CSP/Channel friction (M1.1 spike runs first).

## 4. Phase 2 — Roadmap MVP (v0.1.0)

**Goal:** the Process Roadmap as defined in `PROCESS_ROADMAP_REFINEMENT.md`, plus release readiness.

| Milestone | Content | Effort | Exit criteria |
|---|---|---|---|
| M2.0 API spike | Offline WinVerifyTrust flags + signer extraction + state close; class 60 success/deny rate on test processes; module enumeration access pair; non-admin SCM enumeration; network tables | 8 h | Findings recorded; any API surprises trigger an ADR update before UI work |
| M2.1 Detail adapters | Quick detail (user, elevation, session, cmdline), modules + Tool Help fallback, TCP/UDP tables, services, signature + file metadata; caches + `checked_at`; fixture scenarios | 36 h | Each adapter returns `Field<T>` with reasons; fixtures cover access-denied/protected/empty/success; SCM/module/network/signature calls occur only on demand (verified by call counter) |
| M2.2 Core confidence + model | Parent/child classification with reasons (reported, parent exited, PID reused, timestamps close), children overflow, hubs/counts, summary data, historical mode | 20 h | Snapshot tests for 10 fixtures; every edge has reason + evidence; model has no coordinates |
| M2.3 Layout + canvas | Pure TS layout with tests; Cytoscape conversion, style classes (confirmed/inferred/unavailable/exited/hub), focus card, launch facts card, summary sentence | 36 h | Deterministic layout tests pass; default canvas ≤ ~18 nodes on Chromium fixture; typography/paths readable; no color-only states |
| M2.4 Interactions | Recenter/back/breadcrumb, pan/zoom/fit/center, hub expand (≤12 items), child "+N more", node search + reveal, relation filters, why-panel, refresh details, pin | 20 h | All §5 interactions in `PROCESS_ROADMAP_REFINEMENT.md` work with mouse and keyboard; search finds items in collapsed hubs; recenter updates summary |
| M2.5 Side panel | Node facts, evidence, full virtualized lists (modules/network/services) with search and counts, "checked at" timestamps | 20 h | 1,234 modules / 300 endpoints / 250 children fixtures render without jank; lists show empty vs unavailable distinctly |
| M2.6 Accessibility | List view parity with map model; keyboard focus model; polite announcements; axe-core checks; Narrator pass | 16 h | Keyboard-only acceptance flow passes; list view contains every map fact; Narrator pass recorded; 200% zoom pass |
| M2.7 States + QA + release | Live/paused/historical/loading/error states; PID-reuse and parent-exit live transitions; performance measurements; VM matrix (Win10 22H2, Win11 current; clean + updated); README/license/security/limitations; release checklist; v0.1.0 build | 24 h | All 12 acceptance criteria in `PROCESS_ROADMAP_REFINEMENT.md` §7 pass; budgets recorded; outbound-block test passes for full flow; manual QA checklist signed |

**Total: 180 h (range 155–205 h).**

**Risks specific to Phase 2:** signature edge cases (M2.0 first); canvas usability (test with real users/fixtures at M2.3, before interaction polish); a11y underestimated (list view built from the same model at M2.6, not last-minute).

**Release gate for v0.1.0:** Tier 1 definition of done in `MVP_SCOPE_REVISION.md` §7; owner approves public release and whether to sign the build (Q5).

## 5. Phase 3 — Trust and everyday polish (v0.2.0, Tier 2)

Scope selected from Tier 2 by value; estimate 120–180 h (7–10 weeks part-time) for the full list, less if trimmed.

| Milestone | Content | Effort |
|---|---|---|
| M3.1 Table power | Publisher column with background signature cache; filters menu (signed/unsigned/unknown, network, services, user, elevated); column chooser; copy cell/row | 36 h |
| M3.2 Supported lookups | Catalog signature verification (CryptCATAdmin + `WTD_CHOICE_CATALOG`) with labels; WMI "Try supported method" command-line button | 36 h |
| M3.3 Sharing and reports | Export JSON/CSV via native dialog with warning + hide-values; clear local data; glossary expansion; command palette | 34 h |
| M3.4 Insights | Sparkline since selection; shared-module view (system-wide module scan); optional suspended state only if a documented method is validated | 40 h |
| M3.5 QA/release | Windows integration, performance re-check, network test, release notes | 16 h |

**Dependencies:** M3.1/M3.2 depend on Phase 2 signature/simple caches. M3.4 shared-module needs a new ADR for the system-wide scan cost (§ no longer in 1 Hz tick).
**Exit criteria:** new features are off-path from the tick unless measured; no new access rights; no network; privacy review checklist completed for each.

## 6. Phase 4 — Privileged and advanced features (Tier 3, separate approvals)

Each item needs its own ADR, threat-model update, estimate, and release decision. Do not bundle privilege changes with action features.

| Candidate | Prerequisite | Rough effort | Notes |
|---|---|---|---|
| Opt-in elevated mode (restart as administrator, read-only, badged) | Q6 + security ADR + Q3 unaffected | 20–30 h for the mode + tests | Must design IPC boundary for elevated backend; no actions in the same release |
| ETW live activity (`Microsoft-Windows-Kernel-Process`, events 1/2/5/6) | Elevated mode; capture-status UI | 60–90 h together with mode (shared work) | Forward-looking only; label "event data since capture start"; event IDs verified per build |
| Targeted file-lock lookup (Restart Manager) | New flow + file picker; can be non-elevated | 24–40 h | Answers one file at a time; label limits |
| Process actions (terminate/tree, suspend, priority) — separate module, off by default | Q3 approval + separate security design + confirmation UX + tests | 60–90 h | Never auto-enabled by elevation; test that commands are unreachable when disabled |
| System-wide handle table | Only if proven stable; admin; undocumented layout | not scheduled | High risk; Restart Manager first |
| Session timeline / opt-in recording | Storage design + privacy review + UI | 80–120 h | Local only; user-initiated save/export |
| Signed auto-update | Q4 + key ceremony + release process | 20–40 h | Tauri updater plugin; signed artifacts; opt-in |
| Linux backend | Spike + `SystemInspector` impl | 120–200 h | `/proc`, cgroups, systemd/D-Bus; no parity promise |

## 7. Cross-cutting work (every phase)

- Tests per `TESTING_STRATEGY.md`, revised to: core + mock-fixtures tests in Linux CI; Windows API integration tests in Windows CI; frontend layout/store/list-view tests via Vitest; manual VM matrix and Narrator per release.
- Security review checklist per feature (`SECURITY_REVIEW.md` §5), outbound-block test per release.
- Keep dependencies tiny; run `cargo deny`/`cargo audit`/`npm audit`.
- Release notes list data sources, permissions, and any privacy-relevant change.
- Update the user-facing limitations list whenever a behavior changes.

## 8. Schedule risks (revised)

| Risk | Phase | Probability | Impact | Mitigation / contingency |
|---|---|---|---|---|
| Overrun on Windows API edge cases (signature, modules, SCM) | 2 | Medium–High | +1–2 weeks | M2.0 spike first (8 h); accept "best effort" labels; fixtures drive edge cases |
| Tauri/WebView2 plumbing (CSP, Channel, installer) | 1 | Medium | +1 week | M1.1 spike before UI work; documented CSP exception only for style |
| Table performance at 1,000 processes (handle-per-tick cost) | 1 | Medium | +1 week | Cache path/start time; measure in M1.3; if needed, skip handles for processes with unchanged creation time (start time cached) |
| Canvas readability and map usability | 2 | Medium | +1 week | Hubs + node cap; usability check at M2.3 before interaction work |
| Accessibility/list view effort | 1–2 | Medium | +1 week | Same model drives both views; automated checks early |
| Scope creep ("one more column / filter") | all | High | High | Tier gate rule (`MVP_SCOPE_REVISION.md` §6); owner approval for each addition |
| Name/trademark decision delayed | 0.1–1 | Medium | Blocking | Q1 before repository creation |
| Solo developer availability | all | Medium | Medium–High | Phase 1 ends usable; cut line fixed; lean cut option ready |
| Privacy wording over-claim in docs/marketing | 1–2 | Low–Medium | Medium | Use approved wording; outbound test evidence per release |
| Code signing/SmartScreen not planned in time | 2 release | Medium | Medium | Q5 decision before public release; document unsigned dev builds |

## 9. Plan comparison (Phase 0 → Phase 0.1)

| Item | Phase 0 | Phase 0.1 |
|---|---|---|
| MVP estimate | 9–13 weeks part-time | 17–23 weeks part-time (~305–405 h); 9–12 weeks full-time |
| First deliverable | not defined | Explorer alpha at 150–200 h (8–11 weeks part-time) |
| MVP feature load | Explorer + filters + export + palette + Roadmap with up to 500 visible nodes + pinned + list view + settings | Explorer (6 columns, quick details) + Roadmap with hubs/node cap + list view + settings; filters/export/palette/catalog/WMI/sparkline in Tier 2 |
| OS data | sysinfo + native extras | native only |
| Map layout | Rust | TypeScript pure module |
| IPC tick | events | ordered Channel |
| API validation | mostly "documented/unavailable" | per-API validation + access/offline flags + handle contract |
| Security | CSP `connect-src 'none'` (bug), absolute network claim | corrected CSP, cache-only signature flags, precise claim, new tests |
| Testing | broad strategy | same plus API spike, handle-mask test, outbound-block release test, network fixture sizes |

## 10. What to do immediately after approval (first week)

1. Owner answers Q1, Q2, Q7, Q8, Q11, Q15–Q20 and approves ADR-014…ADR-023.
2. Create repository (after Q1), license files (after Q2), README link fix (docs in `docs/` if Q12 says yes).
3. Start M1.1 (workspace, Tauri shell, CSP, CI, packaging spike) and run the CSP/Channel happy path with one placeholder window; stop at "data exists" — no Phase 2 UI yet.
4. Then M1.2/M1.3 in parallel order (core first, then native baseline), measure the tick cost before building the table.
