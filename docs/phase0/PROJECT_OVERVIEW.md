# ProcessLens — Project Overview

> **Status:** Phase 0 planning draft (December 2026). This package contains no application code.
> **Tagline:** See what's running. Understand why.

## 1. What ProcessLens is

ProcessLens is a privacy-first, open-source desktop application that shows the processes on a computer and helps the user understand how those processes relate to each other.

Most task managers answer the question "what is using my CPU and memory?". ProcessLens answers a different question: **"Where did this process come from, what did it start, and what does it depend on?"**

The central feature is the **Process Roadmap**. When a user selects a process, ProcessLens draws an interactive map of that process and its known relationships. The map looks like a map application: the user can pan, zoom, focus a node, and explore. It is not a flat table and it is not only a tree.

The roadmap shows three types of information:

1. **Origin** — parent process, ancestor chain, executable, command line (when accessible), user, start time.
2. **Children** — processes this process created, with navigation between them.
3. **Dependencies and resources** — loaded modules (DLLs), services, network endpoints, and (after MVP) file handles and activity.

Every item on the map has a clear status: **confirmed**, **inferred**, or **unavailable** (with a reason). The application never shows a guess as a fact.

## 2. Why this project exists

Windows tools already show process lists and process trees. Some show DLLs, handles, and network connections. But this information is separated into panes, tabs, and separate tools:

- A user sees high CPU in a process and wants to know what started it and what it loads.
- A support engineer sees a strange process name and wants to know its parent, publisher, command line, and network use in one place.
- A developer wants to understand which helper processes an application started and which modules they share.

Today this takes several tools and several mental steps. ProcessLens puts the *one selected process and its relationships* into one view, and it is honest about what Windows does and does not let a non-administrator see.

### Honest limits

Windows does not keep a complete history of process relationships. When a parent exits, the parent PID may be reused by an unrelated process. Protected processes deny access. Some data (system-wide handles, real-time kernel event tracing) needs administrator rights. ProcessLens must show these limits, not hide them. See `PROCESS_ROADMAP_SPEC.md` §5 for the confidence model.

## 3. Product differentiation

ProcessLens does **not** claim to be unique because it combines existing features. The combination of a process tree, DLLs, and network connections exists in other tools, for example System Informer.

The genuine differentiation opportunity is this:

1. **Egocentric relationship map.** One view centered on a selected process. Parents, children, modules, services, and network endpoints are placed in one spatial layout that the user can explore, not in separate tabs.
2. **Evidence labels on every relationship.** Each link carries a confidence level and a short explanation of how it was established (for example, "killed by parent PID match; parent creation time is later, so the PID was probably reused → inferred").
3. **Missing data is a first-class state.** "Unavailable" always names the reason and, when known, what would unlock it (for example, "requires administrator access").
4. **Privacy-first by design.** No telemetry, no accounts, no network connections, no background collection. Read-only, non-admin by default.

Items 1–4 together are the product. Item 2 and item 3 are the parts that competitors do not present as a single, consistent model.

## 4. Audience

| Audience | Need | How ProcessLens helps |
|---|---|---|
| Developers | Understand helper processes, modules, and spawned tools | Roadmap of origin, children, and loaded modules |
| Power users | Find out what a process is and where it came from | Plain-language explanations, publisher, command line, parent chain |
| IT support and help-desk staff | Explain a process on a user's machine without guesswork | Evidence labels and clear "unavailable" reasons; no admin needed for own-session processes |
| Security learners and students | Learn how Windows process trees work | Interactive map with explainable relationships |
| Privacy-conscious users | Inspect the system without a tool that phones home | No network code, no telemetry, open source |

Not a primary audience: malware analysts who need kernel-level debugging, memory editing, or driver-backed capture. Those users have System Informer and Procmon. ProcessLens should not try to replace them.

## 5. Product identity

- **Tone:** Calm, precise, technical, honest. A modern developer tool, not a legacy Windows utility.
- **Visual:** Clean dark and light themes, high information density with clear grouping, no decorative noise.
- **Name:** "ProcessLens" — a lens that makes process relationships visible. **Note:** the name is already used by other projects (see `TECHNICAL_RESEARCH.md` §6). A name review is an open decision (`DECISIONS.md` Q1).
- **License:** Proposed dual license MIT OR Apache-2.0 (owner approval needed; see `DECISIONS.md` ADR-010).

## 6. Scope at a glance

**MVP (v0.1) — read-only, non-admin, Windows 10 22H2+ and Windows 11:**

- Process Explorer: live list with search, filter, sort, hierarchy, details.
- Process Roadmap: origin, children, loaded modules, services, network endpoints, publisher information, confidence labels.
- Dark and light themes, keyboard navigation, explanations for system terms.
- No telemetry, no network access, no background collection.

**After MVP (planned, not promised):**

- Opt-in elevated mode for wider visibility (v0.2).
- Opt-in event monitoring (ETW) for start/stop and image-load events (v0.2).
- Targeted file-lock lookup ("which process locks this file?") (v0.2).
- Explicit, separate process actions such as termination (v0.2, off by default).
- Session history and timeline (v0.3).
- Linux support research (v0.4+).

**Explicit non-goals:** remote monitoring, cloud service, accounts, built-in AI, process memory editing, kernel driver, malware verdicts, replacing Task Manager for everyday resource monitoring.

## 7. Development principles

1. Avoid unnecessary complexity. Start with one process, one window, few moving parts.
2. Prefer documented Windows APIs. Use undocumented interfaces only where needed, isolated behind one adapter, and mark their results as "inferred" or with a caveat.
3. Do not invent capabilities. If the platform cannot answer, show "unavailable".
4. Keep monitoring light: 1 Hz default, lazy loading for expensive data, cache static data (publisher, modules).
5. MVP must be achievable by one developer. Each phase must end in a usable build.
6. Read-only by default. Any state-changing action is separate, explicit, and absent from the MVP.

## 8. Documentation index (Phase 0 package)

| File | Content |
|---|---|
| `PROJECT_OVERVIEW.md` | This file: vision, audience, identity, scope |
| `PRODUCT_REQUIREMENTS.md` | Functional and non-functional requirements with MVP markers |
| `TECHNICAL_RESEARCH.md` | Existing tools, Windows APIs, UI and graph libraries, licenses |
| `ARCHITECTURE.md` | Components, crates, data model, IPC, diagrams |
| `PROCESS_ROADMAP_SPEC.md` | Detailed specification of the Process Roadmap |
| `SECURITY_AND_PRIVACY.md` | Threat model, permissions, privacy requirements |
| `UX_DESIGN.md` | Navigation, interactions, visual direction, wireframes |
| `ROADMAP.md` | Development phases, milestones, effort, exit criteria |
| `TESTING_STRATEGY.md` | Unit, integration, performance, platform, manual QA |
| `DECISIONS.md` | Architecture decision records and open questions |
| `README_DRAFT.md` | Draft GitHub-facing README |

## 9. Phase 0 checklist

- [x] Research existing tools and APIs with sources
- [x] Requirements, architecture, roadmap spec. security, UX, roadmap, testing, decisions
- [x] Distinguish confirmed from inferred from unavailable everywhere
- [x] Identify risks and open decisions
- [x] No application source code, no dependencies added
- [ ] Owner approval of decisions in `DECISIONS.md` (pending)
- [ ] Name and license confirmed by owner (pending)
