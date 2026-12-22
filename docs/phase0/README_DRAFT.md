# ProcessLens

> **See what's running. Understand why.**

**Status: Phase 0 — planning and architecture. No application code exists yet.**
This repository currently contains the planning package for the first version. See "Project status" below.

ProcessLens is a privacy-first, open-source desktop application for Windows 10 and Windows 11. It shows the processes on your computer and helps you understand how they relate to each other.

Most task managers show what uses CPU and memory. ProcessLens shows **where a process came from, what it started, and what it depends on** — in one interactive view called the **Process Roadmap**.

> ProcessLens is a planned project. Feature descriptions below describe the design target for v0.1, not available software.

## Why ProcessLens

Windows already has strong tools. Task Manager is fast. Sysinternals Process Explorer is excellent for process trees, handles, and DLLs. System Informer is a powerful open-source process manager. We respect these tools and do not try to replace all of them.

ProcessLens focuses on one question:

**When you select a process, how does it relate to everything around it?**

- **A map, not a tab hunt.** Parents and children, loaded DLLs, network endpoints, and hosted services are placed in one spatial view around the selected process. Pan, zoom, click, and recenter on any related process.
- **Evidence, not guesses.** Every relationship is marked **confirmed**, **inferred**, or **unavailable**. "Why is this here?" shows the source and the time.
- **Honest about limits.** Windows cannot show everything to a standard user. Protected processes deny access. Parent links cannot be proven after the parent exits. PID numbers get reused. ProcessLens names these limits instead of hiding them or showing a plausible number.
- **Private by design.** No telemetry. No account. No network connection. No background collection. Read-only and non-admin by default.

## Planned features (v0.1)

### Process Explorer

- Live process table: name, PID, PPID, CPU %, memory, status, start time, publisher, executable path.
- Search and filters (for example: unsigned, has network endpoints, hosts services).
- Sort by any column; flat table or process hierarchy.
- Live monitoring at 0.5 s, 1 s, 2 s, 5 s, or manual; pause and resume.
- Process details: origin, command line (when accessible), modules, network endpoints, services, publisher and signature.
- When a selected process exits, its last known details stay as a pinned snapshot marked with the exit time.

### Process Roadmap

Select a process and open an interactive map with:

- **Origin** — parent and ancestor chain, executable, command line (when accessible), user, start time, signature/publisher.
- **Children** — processes it created, with live status; double-click a child to recenter on it.
- **Modules** — loaded DLLs, grouped and searchable.
- **Network** — TCP/UDP endpoints owned by the process.
- **Services** — Windows services hosted in the process.
- **Confidence labels** on every link: solid = confirmed, dashed = inferred, dotted ghost = not visible (with reason).
- **Accessible list view** of the same relationships for keyboard and screen-reader users.

### Design targets

- Dark and light themes.
- Keyboard-friendly navigation and a glossary for system terms.
- Low resource use: about 1% of one CPU core at the default 1 s refresh, under ~200 MB memory in typical use (to be measured and tuned).

## What ProcessLens does not do (v0.1)

- No process termination, suspension, or priority changes. The first version is read-only.
- No administrator requirement. Elevation is planned as an explicit, optional later feature.
- No ETW event capture in v0.1 (planned later, opt-in, administrator rights required by Windows).
- No system-wide file-handle scanning in v0.1 (planned later as a targeted feature).
- No remote monitoring, cloud service, accounts, telemetry, AI, kernel driver, or process memory editing.
- No malware verdicts or online reputation checks.

## Privacy

- **No telemetry or analytics.**
- **No accounts or sign-in.**
- **No network connections.** The app does not include an HTTP client.
- **No background collection.** Monitoring stops when the app closes.
- **Read-only.** Process handles are opened with query access only.
- **Local data only.** Settings are stored in a local config file. Process data stays in memory unless you export it yourself.
- **You should know:** command lines and network endpoints can contain sensitive information, such as tokens or internal host names. Treat screenshots and exports with care. ProcessLens offers a "Hide sensitive values" option.

## Limitations you should know

ProcessLens shows what Windows lets a standard user observe:

- Processes that run as administrator, as another user, or as protected system processes may hide their command line, modules, or other details. ProcessLens shows "Unavailable" and the reason.
- A process is identified by PID **and** start time. If a parent has exited and its PID was reused, ProcessLens does not draw the newer process as the parent. It marks the parent as exited or inferred.
- The Roadmap describes processes observed **since monitoring started**, not everything since boot. Very short-lived processes can start and exit between two samples.
- CPU % is relative to total logical CPU capacity. Numbers may differ slightly from Task Manager, which uses a different counter basis for its overall CPU display.

## Roadmap (development phases)

| Phase | Content | Status |
|---|---|---|
| 0 | Research, requirements, architecture, specifications | In review |
| 1 | Rust workspace, Tauri shell, non-admin process table, details | Planned |
| 2 | Process Roadmap (v0.1.0) | Planned |
| 3 | Opt-in elevated mode, opt-in event monitoring, targeted file-lock lookup (v0.2) | Planned |
| 4 | Separate action features (off by default), session timeline (v0.3) | Planned |
| 5 | Linux backend research | Future |

Development targets v0.1 for Windows 11 and Windows 10 22H2 (64-bit). Phase 1 starts after the project owner approves the architecture decisions.

## Technology (proposed)

- **Rust** — core logic and Windows access
- **Tauri 2** — desktop shell with system WebView2
- **Svelte 5 + TypeScript** — interface
- **Cytoscape.js** — interactive graph rendering, with deterministic layout computed in Rust
- **`windows` crate + `sysinfo`** — Windows API calls and baseline process data
- **Windows APIs** — Tool Help, process query APIs, PSAPI module enumeration, IP Helper TCP/UDP owner tables, Service Control Manager, WinVerifyTrust (Authenticode)

No network libraries, no telemetry SDK, no database.

## Documentation (Phase 0 package)

- [PROJECT_OVERVIEW.md](PROJECT_OVERVIEW.md) — vision, audience, identity, scope
- [PRODUCT_REQUIREMENTS.md](PRODUCT_REQUIREMENTS.md) — functional and non-functional requirements
- [TECHNICAL_RESEARCH.md](TECHNICAL_RESEARCH.md) — existing tools, Windows APIs, UI and graph libraries
- [ARCHITECTURE.md](ARCHITECTURE.md) — components, data model, IPC, diagrams
- [PROCESS_ROADMAP_SPEC.md](PROCESS_ROADMAP_SPEC.md) — the defining visualization, confidence model
- [SECURITY_AND_PRIVACY.md](SECURITY_AND_PRIVACY.md) — threat model, permissions, privacy rules
- [UX_DESIGN.md](UX_DESIGN.md) — navigation, interactions, visual direction
- [ROADMAP.md](ROADMAP.md) — phases, milestones, effort, risks
- [TESTING_STRATEGY.md](TESTING_STRATEGY.md) — test plan, fixtures, performance budgets
- [DECISIONS.md](DECISIONS.md) — ADRs and open questions for the owner

## Contributing

Contributing guidelines will be added at Phase 1. Early design feedback is welcome. For now, please open an issue to discuss the design documents before proposing code.

## License

Proposed: MIT OR Apache-2.0 (pending owner approval). See `DECISIONS.md` ADR-010.

## Name note

"ProcessLens" is also the name of an unrelated Android project (MIT) and other small projects. This project is not affiliated with them. A final name check is part of Phase 0 decisions.
