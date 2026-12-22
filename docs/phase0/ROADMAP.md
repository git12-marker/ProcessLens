# ProcessLens — Development Roadmap

> **Status:** Phase 0 draft. Phase 1 starts only after owner approval.
> Estimates assume **one developer**, part-time (~15–20 h/week), solo. Calendar ranges are planning ranges, not commitments.

## 1. Phase overview

| Phase | Name | Goal | Estimated effort | Release |
|---|---|---|---|---|
| 0 | Planning | This package; owner decisions | Done (pending approval) | — |
| 1 | Foundation | Rust workspace, Tauri shell, non-admin process table with live updates, details, themes | 4–6 weeks | v0.1.0-alpha |
| 2 | Roadmap MVP | Process Roadmap with origin, children, modules, network, services, publisher, confidence model, list view | 5–7 weeks | v0.1.0 |
| 3 | Trust and reach | Opt-in elevation, ETW activity (opt-in), targeted file-lock lookup, export, glossary polish | 4–6 weeks | v0.2.0 |
| 4 | Actions and history | Explicit actions (termination, off by default), session timeline, accessibility and performance pass | 4–6 weeks | v0.3.0 |
| 5 | Cross-platform research | Linux backend via the `SystemInspector` trait | 4–8 weeks (research first) | v0.4.0 |

MVP = **v0.1.0** = Phase 1 + Phase 2. Target: roughly 9–13 weeks of part-time work, realistic for a solo developer if the scope stays fixed.

## 2. Phase 0 — Planning and decisions (this phase)

**Deliverables:** all files in this package; no code; no dependencies.

**Exit criteria:**
- Owner approves or changes ADR-001 to ADR-013 (`DECISIONS.md`).
- Owner answers Q1 (name) and Q2 (license), Q4 (update policy), Q5 (signing).
- Scope of v0.1 confirmed (read-only, non-admin; file handles and ETW excluded).

**Risks to resolve before Phase 1 starts:** name collision; whether Windows 10 minimum build is 22H2; frontend framework final choice (Svelte 5 vs React/XYFlow fallback).

## 3. Phase 1 — Foundation (v0.1.0-alpha, 4–6 weeks)

### Milestones

| Milestone | Content | Est. |
|---|---|---|
| M1.1 Workspace skeleton | Cargo workspace (`core`, `platform`, `app`), Tauri 2 + Svelte 5 + TS + Vite, CI (fmt, clippy, test, build), capability config with no plugins | 3–5 days |
| M1.2 Core domain | `ProcessKey`, `Field<T>`, `Confidence`, `UnavailableReason`, tree builder with cycle guard, unit tests with fixtures | 4–5 days |
| M1.3 Windows baseline inspector | `sysinfo` baseline + `windows` extras (session, handle count, elevation), `MockInspector` reading fixtures | 5–7 days |
| M1.4 Sampler + IPC | Sampler thread, diff events, pause/resume, refresh interval, `get_snapshot` | 4–6 days |
| M1.5 Explorer UI | Virtualized table, search, filters, sort, tree mode, details panel (overview, origin, modules, network, services tabs), pin-on-exit | 8–10 days |
| M1.6 Shell, themes, settings | App shell, status bar, dark/light/system themes, settings persistence, glossary, command palette (if time) | 4–6 days |
| M1.7 Alpha hardening | CPU/memory measurement against budgets, error states, accessible names | 3–4 days |

**Exit criteria:** app runs non-admin on Windows 10 22H2 and Windows 11; shows 1,000+ processes live with search/sort/filter/hierarchy; details panel shows all "unavailable" states correctly; no network capability; NFR-101 to NFR-107 measured; alpha build available.

**Out of scope for Phase 1:** the Roadmap, ETW, elevation, actions, history.

## 4. Phase 2 — Roadmap MVP (v0.1.0, 5–7 weeks)

### Milestones

| Milestone | Content | Est. |
|---|---|---|
| M2.1 Data gathering | Lazy origin info (class 60 command line, path, user, session, elevation), modules via `EnumProcessModulesEx`, network via owner-PID tables, services via SCM, publisher/signature via `WinVerifyTrust` + version resource; all returning `Field<T>` | 8–10 days |
| M2.2 Confidence & graph model | Relationship classification rules (confirmed/inferred/unavailable) with evidence records; PID-reuse and parent-exited cases; tests | 4–5 days |
| M2.3 Roadmap model + layout (Rust) | Deterministic layered layout, groups, overflow, stability rules; snapshot tests | 4–5 days |
| M2.4 Cytoscape rendering | Elements/styles from `RoadmapModel`, pan/zoom, selection, recenter, breadcrumb, legend, ghost nodes, live label updates | 8–10 days |
| M2.5 Side panel, why-popover, list view | Evidence panel, "Why is this here?", companion accessible list, relation filters, search in map | 4–6 days |
| M2.6 Roadmap states | Pinned/exited, paused, nothing-observed, large lists, loading, errors, keyboard navigation | 4–5 days |
| M2.7 Benchmark and QA | 500-node prototype benchmark, protected/elevated tests, VM matrix, accessibility pass, docs | 4–5 days |

**Exit criteria (v0.1.0):**
- All §10 acceptance criteria in `PROCESS_ROADMAP_SPEC.md` pass.
- No process handle is opened for modules until the Roadmap is opened.
- No network capability; no admin request.
- README, license, CONTRIBUTING (brief), security policy, and privacy statement published.
- Known limitations documented (parent exited, protected processes, command-line access).
- Public release decision by owner (code signing recommended).

## 5. Phase 3 — Trust and reach (v0.2.0, 4–6 weeks)

**Candidate scope (owner picks):**

1. Opt-in elevated mode ("Restart as administrator") for wider visibility; clear badge; no actions. Requires ADR.
2. Opt-in ETW live capture (`Microsoft-Windows-Kernel-Process`: 1 ProcessStart, 2 ProcessStop, 5 ImageLoad, 6 ImageUnload) shown as an activity strip; requires admin or Performance Log Users; event IDs can change across Windows builds → label as "event data since capture start".
3. Targeted "which process locks this file?" via Restart Manager; elevated handle table only if it proves stable.
4. Export improvements (JSON/CSV, fields selector, sensitive-data warning).
5. Performance pass: 2k-node cap test, large child lists, shareable/pinnable views (local only).

**Exit criteria:** each new data source has a privacy review; capabilities unchanged (no network); feature flags off by default for elevated features; tests for denied access.

## 6. Phase 4 — Actions and history (v0.3.0, 4–6 weeks)

**Candidate scope (needs explicit owner approval; riskier):**

1. Separate actions module: terminate process / tree, with confirmation, off by default, audit dialog. Requires new ADR and threat-model update.
2. Session timeline: local, opt-in recording of snapshots/events (ring buffer in memory; save only by user action).
3. Accessibility certification pass, localization groundwork (strings externalized), high-contrast support.
4. Optional signed auto-update (if Q4 says yes).

**Exit criteria:** threat model updated; tests prove actions unavailable when disabled; no default-on behavior that changes data.

## 7. Phase 5 — Linux research (v0.4.0+)

- Spike: `/proc` sources (`stat`, `status`, `cmdline`, `exe`, `maps`, `fd`, `/proc/net/tcp*`, cgroups, systemd/D-Bus services).
- `LinuxInspector` behind `SystemInspector`; map capabilities to `NotSupportedOnThisSystem` where no equivalent exists.
- Tauri 2 Linux (WebKitGTK 4.1) packaging; platform-specific glossary.
- No promise of parity with Windows.

## 8. Cross-cutting work (every phase)

- Tests at the level defined in `TESTING_STRATEGY.md`.
- Security/privacy checklist for each feature (`SECURITY_AND_PRIVACY.md` §7).
- Keep dependency set small; run audit tools in CI.
- Release notes with data-source and permission changes.
- Documentation updates: user guide page per feature, limitations section.

## 9. Risks and mitigations

| Risk | Phase | Probability | Impact | Mitigation / contingency |
|---|---|---|---|---|
| Scope creep (trying to match System Informer) | 1–4 | High | High | Fixed MVP; non-goals list; each new feature needs an ADR |
| Tauri/WebView2 frictions (IPC perf, CSP, packaging) | 1 | Medium | Medium | Early spike M1.1/M1.4; compact diffs; fallback: native egui graph is possible but would be a major ADR |
| Undocumented command-line class or handle table changes | 2–3 | Low–Medium | Medium | Adapter isolation; graceful `Unavailable`; test on Windows Insiders |
| Parent/PID-reuse logic wrong | 2 | Medium | High (trust) | Fixture tests; held-out real captures; explicit inferred labels |
| Accessibility of canvas map | 2 | Medium | Medium | Companion list view shipped with map; keyboard tests each milestone |
| Solo developer availability | all | Medium | High | Phases end in usable builds; MVP cut line clearly before Phase 3 |
| Name collision / trademark | 0–1 | Medium | Medium | Owner decides before repo/package creation |
| Code signing cost / SmartScreen warnings | 2 | High | Medium | Decide Q5 before public release; document unsigned-dev builds |
| WebView2 missing on old Win10 | 1 | Low | Low | Installer bootstrapper option; minimum Win10 22H2 |
| Elevated mode design flaw (Tauri IPC into elevated backend) | 3 | Medium | High | Dedicated security review and ADR before implementation |

## 10. MVP definition (cut line)

**In v0.1.0:**
- Non-admin, read-only, Windows 10 22H2+ and Windows 11 (64-bit).
- Explorer with search/filter/sort/tree/details/pause/refresh.
- Roadmap with origin, children, modules, network, services, publisher/signature, confidence labels, evidence popovers, accessible list view, pinned exited state.
- Dark/light themes, settings, glossary, keyboard shortcuts.
- No telemetry, no network, no admin, no actions, no history, no file handles, no ETW.

**Not in v0.1.0:** everything in Phases 3–5, Linux, installer auto-update, localization, code-signed store listing (decision pending).

## 11. Success criteria for v0.1.0

- A user can answer "where did this process come from, what did it start, and what does it load/connect to?" for a same-user process in under 30 seconds without administrator rights.
- The app never shows a guess as a fact, and never shows a blank state where data was unavailable.
- Measurements: idle CPU ≤ 1% of one core at 1 Hz; memory ≤ 200–300 MB; cold start ≤ 2 s; Roadmap open ≤ 1 s.
- Zero network sockets from the app (verified with a network monitor).
- At least a few external users can build from source and run the test suite without Windows-specific setup for core tests.
