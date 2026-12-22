# ProcessLens — Decisions and Open Questions

> **Status:** Phase 0 record, December 2026. **All ADRs below are proposals awaiting owner approval.** The owner makes the final call. Change an ADR only by adding a new ADR that supersedes it.

## Part A — Architecture Decision Records

Format: Status · Context · Decision · Alternatives considered · Consequences.

---

### ADR-001 — Desktop shell: Tauri 2

- **Status:** Proposed
- **Context:** Rust-first app for Windows 10/11 with a live table and an interactive node map. Needs a maintained, permissively licensed shell with a strong security boundary.
- **Decision:** Use Tauri 2 (2.13.x line; pin exact version at Phase 1 start) with WebView2 on Windows. Rust backend owns all OS access; frontend renders only.
- **Alternatives:** egui/eframe (all-Rust, no webview; younger graph widget ecosystem, weaker accessibility story); iced (0.x, accessibility gaps); Slint (GPL/commercial license path); Dioxus (same role as Tauri); GPUI (pre-1.0); Flutter (adds Dart); Electron (bundled Chromium, 100 MB+).
- **Consequences:** (+) mature web graph libraries, small footprint, capability security, Linux path via WebKitGTK. (−) two languages, WebView2 runtime dependency and memory, IPC serialization cost → mitigated by compact diffs and lazy requests.

### ADR-002 — Frontend: Svelte 5 + TypeScript + Vite

- **Status:** Proposed
- **Decision:** Svelte 5 with TypeScript and Vite; state with runes; no UI component framework dependency in MVP (small local components + CSS tokens).
- **Alternatives:** React (larger ecosystem, natural fit with React Flow fallback); Vue; vanilla TS.
- **Consequences:** (+) small bundle, simple reactivity, framework-agnostic Cytoscape use. (−) smaller component ecosystem; if the team prefers the XYFlow fallback, React is the safer pick (Q11).

### ADR-003 — Roadmap rendering: Cytoscape.js with app-owned layout

- **Status:** Proposed
- **Decision:** Render with Cytoscape.js (MIT, 3.35.x). Layout is computed deterministically in Rust (`processlens-core::roadmap`), not by a force simulation. Fallback if custom node UI/accessibility needs dominate: Svelte Flow / React Flow (XYFlow).
- **Alternatives:** sigma.js (WebGL, renderer only), vis-network (hierarchical built in, less precise semantics), D3 (too much custom work for MVP), XYFlow (DOM cost at scale), egui_graphs (only if shell changes to egui).
- **Consequences:** (+) stable positions on live update, testable layout, styling for confidence states. (−) must build layout and accessible companion list ourselves (already specified). Validate with a 500-node prototype in M2.7.

### ADR-004 — OS data source: `sysinfo` baseline + `windows` crate extras

- **Status:** Proposed
- **Decision:** Obtain the baseline process list via `sysinfo` 0.40.x (MIT, cross-platform). Add Windows-specific data with Microsoft's `windows` crate: command line (native class 60), path, modules, network endpoints, services, publisher/signature, elevation, session, handle count. Build 64-bit only.
- **Alternatives:** All-native `windows` crate + Tool Help / `NtQuerySystemInformation` (more control, more code, no Linux reuse); WMI (too slow for 1 Hz); all via `sysinfo` only (missing key features).
- **Consequences:** (+) less code, Linux path partly ready. (−) two sources must agree on the process key; refresh `sysinfo` before identity checks; `sysinfo` `cmd()` may prompt for admin on some processes (supplement with class 60 and map failures to `Unavailable`).

### ADR-005 — Process identity and confidence model

- **Status:** Proposed
- **Decision:** A process is identified by `ProcessKey { pid, creation_time_utc }`. Every relation has `Confirmed`, `Inferred(reason)`, or `Unavailable(reason)`, plus an evidence record (source API, observed time, note). PID reuse and missing parents are inferred, never confirmed. UI never shows a parent link to a process created after the child.
- **Alternatives:** PID-only identity (wrong on reuse); "best effort, hide uncertainty" (breaks trust promise); boolean "known/unknown" (loses the important middle state).
- **Consequences:** (+) honest, testable; core of the product. (−) more types and UI states; users must read reasons (mitigated with short plain-language text).

### ADR-006 — Non-admin by default; elevation opt-in later

- **Status:** Proposed
- **Decision:** v0.1 runs with the user's standard token and opens handles with query rights only. No `SeDebugPrivilege`, no auto-elevation. Any elevated mode is a later, explicit, user-initiated, visibly badged relaunch (v0.2+), read-only first.
- **Alternatives:** Require admin at start (violates privacy principle, scares users, blocks same-user visibility); helper service (complexity, attack surface).
- **Consequences:** (+) low risk, easy install, honest "requires administrator" messages. (−) some data is unavailable for other users/elevated processes (accepted; explained in UI).

### ADR-007 — Read-only MVP; dangerous actions separate and deferred

- **Status:** Proposed
- **Decision:** No process termination or any state-changing action in v0.1. If added (v0.2+), actions go in a separate module/command namespace, off by default, with confirmation, and require an ADR and threat-model update.
- **Alternatives:** Include terminate in MVP (out of scope, risk); never add actions (possible, but users may expect it later).
- **Consequences:** (+) clear trust message, smaller test surface. (−) some users will still need Task Manager/System Informer for actions (acceptable; documented).

### ADR-008 — ETW and file handles are post-MVP, opt-in

- **Status:** Proposed
- **Decision:** No ETW session and no system-wide handle enumeration in v0.1. ETW (`Microsoft-Windows-Kernel-Process`, events 1/2/5/6) is a later opt-in feature that requires admin or Performance Log Users; event IDs can change across builds, so results are labeled "event data since capture start; requires administrator". File handles: prefer Restart Manager targeted lookup; native handle table only if proven stable.
- **Alternatives:** ETW in MVP (elevation conflicts with ADR-006; more scope); undocumented handle table in MVP (fragile and needs admin).
- **Consequences:** (+) realistic solo MVP. (−) no live start/stop activity markers in v0.1 (documented limitation).

### ADR-009 — No telemetry, no accounts, no network in MVP

- **Status:** Proposed
- **Decision:** The app contains no HTTP client, no telemetry, no analytics, no crash upload, no auto-update in v0.1. Strict CSP with `connect-src 'none'`. No background collection after window close.
- **Alternatives:** Opt-in anonymous stats (hard to defend for this product); auto-update from the start (adds network and key management).
- **Consequences:** (+) strongest privacy story; simple threat model. (−) manual downloads for updates; no usage insight (fine).

### ADR-010 — Project license: MIT OR Apache-2.0

- **Status:** Proposed — **owner approval required**
- **Decision:** Dual-license the code under MIT OR Apache-2.0 (typical Rust ecosystem choice; compatible with all proposed dependencies).
- **Alternatives:** MIT only (simpler); Apache-2.0 only (patent grant, slightly more formal); GPL-3.0 (copyleft; conflicts with dependency compatibility preferences? not blocking, but limits reuse).
- **Consequences:** Dependencies: Tauri, `windows`, serde, sysinfo, Cytoscape.js, Svelte, Vite are all MIT/Apache/BSD/ISC compatible. Slint avoided because of its GPL/commercial model. Note: the existing Android project `Dreamucxe/ProcessLens` is MIT — if the name is kept, avoid implying affiliation.

### ADR-011 — Configuration storage: local JSON file only

- **Status:** Proposed
- **Decision:** Settings stored as one JSON file in the app's local config directory via Tauri's config path. No database, no history store in MVP. In-memory sparkline data is discarded on exit.
- **Alternatives:** SQLite (unneeded in MVP); registry (opaque, harder to inspect/reset).
- **Consequences:** (+) transparent, easy "clear local data", no process data persisted. (−) session history needs a new decision in v0.3.

### ADR-012 — Frontend/backend protocol: typed commands + compact diffs

- **Status:** Proposed
- **Decision:** Tauri commands in `ARCHITECTURE.md` §5. Backend emits one `process://tick` event per interval with only added/removed/changed rows. Expensive data (modules, endpoints, publisher, roadmap) is pulled per process on demand and cached in Rust. DTOs carry `schema_version`.
- **Alternatives:** Sending the full snapshot every tick (simple, wasteful); generic query API (larger trust surface).
- **Consequences:** (+) low IPC cost, small allow-list. (−) slightly more code for diffing (unit-tested).

### ADR-013 — No "AI" or online enrichment in the product

- **Status:** Proposed
- **Decision:** ProcessLens does not send data to any service and does not include AI-generated explanations. Explanations come from a local glossary and rule-based text.
- **Alternatives:** Optional online lookup of file hashes (privacy conflict, network dependency); built-in LLM (out of scope).
- **Consequences:** (+) privacy consistent, works offline, deterministic. (−) no cloud reputation features (System Informer has opt-in reputation; we explicitly do not).

---

## Part B — Open questions for the owner

Recommendations are listed; the owner decides. Resolve Q1–Q6 before Phase 1 starts; others before the phases that need them.

| ID | Question | Why it matters | Recommendation | Needed by | Owner decision |
|---|---|---|---|---|---|
| **Q1** | Keep the name "ProcessLens"? It is used by an Android project (`Dreamucxe/ProcessLens`, MIT), a VS Code extension, and a hackathon entry. | Repository names, package names, domain, trademark check, user confusion | Before Phase 1, search trademarks in your region and check GitHub/crates/npm; keep only if clear, otherwise choose a name with a free namespace | Phase 1 start | ☐ |
| **Q2** | License: MIT OR Apache-2.0, MIT only, or other? | Contribution terms, reuse, compatibility | MIT OR Apache-2.0 (ADR-010) | Phase 1 start | ☐ |
| **Q3** | Are process actions (terminate, suspend) in scope at all, and when? | Threat model, UX, trust message | Not in v0.1; decide before v0.2. If yes: separate module, off by default | Phase 3 planning | ☐ |
| **Q4** | Update mechanism: manual downloads or signed auto-update? | Privacy (network), operations (signing keys), security | Manual downloads for v0.1; revisit signed updater after v0.1 feedback | Phase 2 release | ☐ |
| **Q5** | Code-signing certificate for Windows releases? | SmartScreen warnings, user trust | Budget for an OV/EV certificate before the first public release; mark dev builds unsigned | Before v0.1.0 public | ☐ |
| **Q6** | Elevated mode design for v0.2: single elevated relaunch vs separate helper; ETW included? | Security boundary, complexity | Single opt-in elevated relaunch, read-only, badged; ETW only inside that mode; separate security ADR first | Phase 3 start | ☐ |
| **Q7** | Minimum Windows 10 build: 22H2 only, or older? | Test matrix, API availability | Windows 10 22H2 (final Win10 release) + Windows 11. Do not promise older Win10 | Phase 1 start | ☐ |
| **Q8** | Target architectures for v0.1: x64 only, or arm64 too? | CI, module enumeration, testing | x64 only for v0.1; evaluate arm64 after MVP | Phase 1 start | ☐ |
| **Q9** | What is the primary audience for launch messaging: developers, IT support, or privacy-conscious power users? | README tone, onboarding examples, docs | Developer + power user; IT support as secondary | Before README final | ☐ |
| **Q10** | Default display of command lines and user names? | Sensitivity of screenshots/exports | Show in UI with a "Hide sensitive values" toggle; never in logs; warn on export | Phase 1 | ☐ |
| **Q11** | Frontend framework: Svelte 5 (proposed) or React 19 (better fallback to React Flow)? | Component ecosystem, a11y of graph fallback | Svelte 5 if we commit to Cytoscape.js; React if the owner wants XYFlow's accessibility and custom-node path as the primary | Phase 1 start | ☐ |
| **Q12** | Where does documentation live: repository root (as now) or `docs/`? | README links, contributor navigation | Move this package into `docs/` at Phase 1; keep `README.md` at root from `README_DRAFT.md` | Phase 1 | ☐ |
| **Q13** | Localization in v0.1? | Scope | English only in v0.1; keep strings externalized for later | Phase 2 | ☐ |
| **Q14** | Should "hide sensitive values" also affect the Roadmap map itself (for streaming/screen sharing)? | UX, privacy | Yes: toggle replaces sensitive values with `••••` everywhere in UI | Phase 2 | ☐ |

## Part C — Implementation risks (summary)

| Risk | Severity | Where handled |
|---|---|---|
| Wrong parent claim from PID reuse | High (trust) | ADR-005, roadmap spec §5, fixtures `pid_reused` |
| Undocumented class 60 changes | Medium | Adapter isolation, graceful `Unavailable` |
| Access-denied makes UI look broken | Medium | Empty/unavailable states in roadmap spec §5.3 and UX §5.3 |
| Tauri IPC/WebView2 frictions | Medium | ADR-012, Phase 1 spike |
| Scope creep toward System Informer | High | Fixed MVP, non-goals, ADR requirement for new features |
| Name collision | Medium | Q1 |
| Solo developer time | High | Phased releases, MVP cut line in `ROADMAP.md` §10 |
| Canvas map accessibility | Medium | Companion list view mandatory in v0.1 |
| Elevated-mode security (v0.2) | High | Q6, separate ADR before build |

## Part D — Approval record

The owner should record approval or changes here (or in the issue tracker later).

| Item | Decision | Date | Notes |
|---|---|---|---|
| ADR-001 to ADR-013 | ☐ Approved ☐ Changes requested | | |
| Q1 Name | | | |
| Q2 License | | | |
| Phase 1 start | ☐ Approved ☐ Not yet | | |
