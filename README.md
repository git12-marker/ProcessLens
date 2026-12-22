<div align="center">

# ProcessLens

### *See what’s running. Understand why.*

[![Version](https://img.shields.io/badge/version-v0.1.0-2563eb.svg)](https://github.com/ezzkill16/ProcessLens)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2022H2%20%7C%2011%20x64-0078d4.svg)](#build--test)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-green.svg)](#license)
[![Stack](https://img.shields.io/badge/stack-Rust%20%C2%B7%20Tauri%202%20%C2%B7%20Svelte%205%20%C2%B7%20Cytoscape.js-0f172a.svg)](#architecture)
[![Read-Only](https://img.shields.io/badge/mode-read--only%20%C2%B7%20non--admin-0d9488.svg)](#security--privacy)

</div>

**ProcessLens v0.1.0** is an open-source, privacy-first, read-only Windows desktop application that inspects running processes and maps how they relate to each other.

Most task managers show what uses CPU and memory. ProcessLens shows **where a process came from, what it started, and what it depends on** — in one interactive view called the **Process Graph**.

> **ProcessLens makes no network requests; signature checks use cached certificates only; no telemetry.**

---

## Why ProcessLens

Windows already has strong tools: Task Manager is fast, Sysinternals Process Explorer excels at trees/handles/DLLs, and System Informer is a deep process manager. ProcessLens focuses on one question: **when you select a process, how does it relate to everything around it?**

1. **A map, not a tab hunt.** Ancestors, children, loaded modules, network endpoints, and hosted Windows services come together in one spatial view centered on the selected process. Pan, zoom, collapse branches, and recenter on any related process.
2. **Evidence, not guesses.** Every relationship carries an explicit confidence state — **Reported by Windows**, **Inferred**, or **Not visible** — plus a **Why?** panel with the data source, observation timestamp, and plain-language limit.
3. **Honest about limits.** A standard Windows user cannot inspect every process. Protected processes deny access, parents exit before their children, and PIDs get reused. ProcessLens identifies processes by `PID + creation time` and explicitly reports what Windows hides instead of inventing values or showing stale parents.
4. **Private by design.** No accounts, no cloud, no telemetry, no updater, no background helpers, no kernel drivers, and no process termination or write access. Read-only and non-admin by default.

---

## v0.1.0 Features

### Process Explorer
- **Live process table** with the six Tier 1 columns ([ADR-021](docs/phase0.1/DECISION_CHANGELOG.md)): **Name**, **PID**, **PPID**, **CPU %**, **Memory (private working set)**, and **Start time**.
- **Search** across process **name**, **PID**, and **executable path**.
- **Flat table or Tree mode** with sibling-group sorting and live diff updates over an ordered Tauri `Channel`.
- **Configurable monitoring**: pause/resume and adjustable refresh interval.
- **Quick details panel**: executable path, user, elevation, session, best-effort command line (isolated, feature-gated `class60`), parent link with **Why?**, **Verify signature** button, and **Open Process Graph**.
- **Pinned exited snapshots**: when a selected process terminates, its last observed details stay visible and clearly marked with the exit time.
- **Hide sensitive values toggle**: masks command lines, user names, and paths in the UI for safer screen sharing.

### Process Graph
- **Semantic graph model in Rust, deterministic layout in TypeScript** ([ADR-015](docs/phase0.1/DECISION_CHANGELOG.md)): `processlens-core` builds the coordinate-free semantic `RoadmapModel`; `ui/src/lib/roadmap/layout.ts` computes deterministic positions rendered as a crisp interactive **HTML + SVG node-card canvas** (pan, zoom, Bézier link curves, live-updating focus/child metrics, hover-to-focus actions).
- **Regions and resource hubs** ([ADR-016](docs/phase0.1/DECISION_CHANGELOG.md)):
  - **Origin** — reported parent and ancestor chain, launch facts, and offline signature status.
  - **Children** — processes linked to the focus node, with live status and recenter support.
  - **Modules** — loaded DLLs as a hub (count, state, checked-at time) with searchable full list in the side panel.
  - **Network** — TCP/UDP owner-PID endpoints (IPv4 and IPv6) as a hub with full list in the side panel.
  - **Services** — hosted Win32 services from the Service Control Manager as a hub with full list in the side panel.
- **Confidence model** ([ADR-020](docs/phase0.1/DECISION_CHANGELOG.md)):
  - **Reported by Windows** — OS-reported PPID is live in the same snapshot and started earlier than the child. *(ProcessLens never claims "confirmed creator" because Windows allows a creator to spoof a different parent PID via `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`.)*
  - **Inferred** — with explicit reason: *parent exited*, *PID reused*, *timestamps too close*, *timestamps unavailable*, or *cycle detected*.
  - **Not visible** — with explicit reason: *access denied*, *protected process*, *process exited*, etc.
- **Accessible Outline view** — mirrors the same process graph model with semantic headings, lists, counts, states, and actions for keyboard and screen-reader users.
- **Plain-language summary** at the top of the Process Graph generated strictly from observed facts and counts.
- **Offline Authenticode verification** ([ADR-019](docs/phase0.1/DECISION_CHANGELOG.md)) — embedded-only, cache-only (`WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`) with distinct honest labels (for example: *"No embedded signature found (catalog signatures not checked in v0.1)"*). File version `CompanyName` is displayed separately as file metadata.

### Experience & Accessibility
- **Dark, light, and system themes** with non-color state encoding (icons, line styles, shapes, and text labels).
- **Fixed legend bar** outside the panning canvas.
- **Built-in Glossary** explaining Windows process concepts (PID, PPID, PID reuse, private working set, Authenticode, protected processes, and more).
- **Local settings only** — persisted as a small JSON file in the OS user config directory. No process history or snapshot database is written to disk.

---

## Architecture

ProcessLens uses a **three-crate Rust workspace** ([ADR-023](docs/phase0.1/DECISION_CHANGELOG.md)) powered by **pure native Windows APIs** via Microsoft's `windows` crate — **no `sysinfo`** ([ADR-014](docs/phase0.1/DECISION_CHANGELOG.md)).

```mermaid
flowchart LR
    User["User"] --> UI["Svelte 5 + TypeScript UI<br/>(WebView2 · Cytoscape.js preset layout)"]
    subgraph App["processlens.exe (single process, non-admin, read-only)"]
        UI -->|"typed IPC pull commands"| API["processlens-app<br/>(Tauri 2 command allow-list)"]
        API --> SVC["Sampler thread, roadmap<br/>service, bounded caches, settings"]
        SVC --> CORE["processlens-core<br/>(pure domain, identity,<br/>confidence & semantic model)"]
        SVC --> WIN["processlens-windows<br/>(native windows crate,<br/>SystemInspector impl)"]
        SVC -->|"ordered TickDiff stream"| CH["Tauri Channel"]
        CH --> UI
    end
    WIN -->|"query rights only"| OS["Windows APIs<br/>(Tool Help, PSAPI, IP Helper,<br/>SCM, WinVerifyTrust cache-only)"]
    UI -. "connect-src ipc: http://ipc.localhost" .- API
    WIN x--x NET(("Internet<br/>not used")):::off
    classDef off stroke-dasharray:4 4,color:#888
```

| Path | Crate / Package | Responsibility | Key Rules |
|---|---|---|---|
| `crates/core` | `processlens-core` | Process identity (`ProcessKey`), availability/confidence types, tree & cycle rules, semantic `RoadmapModel`, diff logic | Zero `windows`, zero `unsafe`, zero Tauri, cross-platform testable |
| `crates/windows` | `processlens-windows` | Native `SystemInspector` via `windows` crate: Tool Help baseline, `GetProcessTimes`, `GetProcessMemoryInfo` EX2, `QueryFullProcessImageNameW`, isolated `class60` command line, `EnumProcessModulesEx`, TCP/UDP tables, SCM services, offline `WinVerifyTrust` | No `sysinfo`, strict handle-rights contract, centralized `UnavailableReason` mapping |
| `crates/app` | `processlens-app` | Thin Tauri 2 shell: typed read-only IPC commands, ordered tick `Channel`, sampler thread, bounded caches, local JSON settings | No direct `windows` calls, strict CSP, `withGlobalTauri: false`, zero Tauri plugins |
| `ui` | `processlens-ui` | Svelte 5 + TypeScript + Vite frontend, pure deterministic roadmap layout (`ui/src/lib/roadmap/layout.ts`), Cytoscape.js preset rendering, List View | Zero HTML sinks for OS strings, no remote origins, Vitest layout tests |

---

## Performance Baseline (Phase 1.1)

Measured on a **Windows 11 Home (10.0.26300, x64)** laptop with an **Intel N150** (4C/4T low-power CPU) and **7.75 GB RAM** in a standard non-elevated session (release builds):

| Metric | Measured Result |
|---|---|
| Sampler median time (274 processes, 40 runs) | **~29.4 ms** (p95: 48.6 ms) |
| Access-denied rate (standard user) | **~49%** (135 / 274 processes) |
| Steady-state tick diff payload | **~10 KB typical** (range: 7.1–24.9 KB; initial snapshot: 108.0 KB) |
| Roadmap build time (backend) | **156–289 µs** |
| Channel → UI latency (1000 ms interval) | **2–11 ms** |
| Rust backend memory (1000 ms interval) | **~30 MB working set** (~5.8 MB private) |

See [docs/phase1.1/PERFORMANCE_REPORT.md](docs/phase1.1/PERFORMANCE_REPORT.md) for methodology, hardware details, WebView2 overhead, 250 ms vs 1000 ms comparisons, and what was not measured.

---

## Build & Test

### Prerequisites
- **Windows builds:** Windows 10 22H2 or Windows 11 (x64), Rust stable (MSVC toolchain), Visual Studio Build Tools (C++ workload), Node.js 22+, and the Microsoft Edge WebView2 runtime.
- **Cross-platform checks (Linux/macOS):** Rust stable (`rustfmt`, `clippy`) and Node.js 22+ for `processlens-core` and the UI.

### Windows (PowerShell)

```powershell
# 1. Install UI dependencies and verify/build the frontend
Set-Location ui
npm ci
npm run check
npm test
npm run build
Set-Location ..

# 2. Check formatting, lint, and test the entire Rust workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 3. Build the release desktop executable (without installer bundle)
Set-Location crates/app
..\..\ui\node_modules\.bin\tauri.cmd build --no-bundle
Set-Location ..\..

# Executable output:
# target\release\processlens.exe
```

### Cross-platform (core + UI only)

```sh
cargo fmt --check
cargo clippy -p processlens-core --all-targets -- -D warnings
cargo test -p processlens-core

cd ui
npm ci
npm run check
npm test
npm run build
```

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `/` or `Ctrl+F` | Focus search |
| `Ctrl+R` | Pause or resume live monitoring |
| `Ctrl+Enter` | Open Roadmap for the selected process |
| `Esc` | Go back or close active panel |
| `W` | Open **Why is this here?** evidence panel for the selected node |
| `?` | Show keyboard shortcuts |
| `Arrow keys` / `Tab` | Move selection across table or Roadmap |
| `Enter` | Select or recenter on the focused item |
| `R` | Recenter Roadmap on selected process |
| `+` / `-` | Zoom in / zoom out on the Roadmap canvas |

---

## Security & Privacy

ProcessLens is designed so privacy and read-only guarantees are enforceable in code, not just prose.

- **Precise offline claim:** *"ProcessLens makes no network requests; signature checks use cached certificates only; no telemetry."*
- **Strict handle-rights contract:**
  - `PROCESS_QUERY_LIMITED_INFORMATION` for baseline ticks, token/user/elevation queries, and isolated `class60` command-line retrieval.
  - `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` **only on demand** for the user-selected process when enumerating modules; closed immediately after.
  - **Never requested:** `PROCESS_TERMINATE`, `PROCESS_VM_WRITE`, `PROCESS_VM_OPERATION`, `PROCESS_CREATE_THREAD`, `PROCESS_CREATE_PROCESS`, `PROCESS_DUP_HANDLE`, `PROCESS_SET_INFORMATION`, `PROCESS_SUSPEND_RESUME`, `PROCESS_SET_QUOTA`, or `SeDebugPrivilege`.
- **Hardened Tauri 2 shell ([ADR-017](docs/phase0.1/DECISION_CHANGELOG.md)):**
  - Strict production CSP:
    ```text
    default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost; img-src 'self' data:; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'
    ```
  - `withGlobalTauri: false`, zero Tauri plugins (no shell/fs/http/updater plugins), and custom-command allow-list via `tauri_build::AppManifest`.
  - `verify_signature(key)` accepts only a `ProcessKey` — the frontend cannot supply arbitrary file paths.
- **Offline, embedded-only Authenticode:** calls `WinVerifyTrust` with `WTD_UI_NONE`, `WTD_REVOKE_NONE`, and `WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`; always calls `WTD_STATEACTION_CLOSE`; never retries over the network.

Read [SECURITY.md](SECURITY.md) for the complete security model, threat boundaries, and vulnerability reporting process.

---

## Known Limitations

- **Standard-user visibility:** In a non-elevated session, Windows denies access to roughly half of running processes (~49% in Phase 1.1 measurements). Those rows show what Tool Help exposes and mark restricted fields **Not visible — access denied**.
- **Reported parent ≠ proven creator:** Windows allows a creator to specify an arbitrary parent PID. ProcessLens always labels live parent links **Reported by Windows** and documents this limit in every evidence note.
- **No history before start & short-lived processes:** ProcessLens observes periodic snapshots after launch; processes that start and exit between two ticks can be missed.
- **Close timestamps:** Parent and child processes created within 1000 ms of each other are classified **Inferred — timestamps too close**.
- **Unknown creation time:** Inaccessible processes without a readable creation time fall back to `pid:unknown`, so PID reuse cannot be reliably detected for those entries; links involving them are marked **Inferred — timestamps unavailable**.
- **Embedded signatures only:** Catalog-signed Windows system files are not yet verified in v0.1.0 and are honestly labeled *"No embedded signature found (catalog signatures not checked in v0.1)"*.
- **CPU % scale:** CPU percentage is relative to total logical processor capacity (0–100%) and may differ from Task Manager's summary display basis.
- **Read-only scope:** No terminate/suspend/priority actions, no ETW capture, and no system-wide file-handle scanning in v0.1.0.

See [docs/phase1.1/KNOWN_LIMITATIONS.md](docs/phase1.1/KNOWN_LIMITATIONS.md) for the detailed spike limitation log.

---

## Development Roadmap

| Version | Scope | Status |
|---|---|---|
| **v0.1.0** | Three-crate workspace, native `windows` crate baseline, 6-column Explorer, Process Roadmap with hubs & List View, offline embedded-only Authenticode, strict CSP & handle-rights contract, CI | **Current** |
| **v0.2** | Filters & command palette, Publisher column (cached), catalog signature verification (`CryptCATAdmin*` + `WTD_CHOICE_CATALOG`), opt-in WMI single-PID command-line fallback, user-initiated export (honoring Hide sensitive values), sparklines | Planned |
| **v0.3** | Opt-in elevated mode (separate ADR), opt-in ETW event stream, targeted file-lock lookup (Restart Manager), session timeline, separately gated process actions (off by default) | Planned |

---

## Documentation Index

| Phase | Directory | Key Documents |
|---|---|---|
| **Phase 0** *(historical planning package)* | [`docs/phase0/`](docs/phase0/) | [PROJECT_OVERVIEW.md](docs/phase0/PROJECT_OVERVIEW.md), [PRODUCT_REQUIREMENTS.md](docs/phase0/PRODUCT_REQUIREMENTS.md), [ARCHITECTURE.md](docs/phase0/ARCHITECTURE.md), [PROCESS_ROADMAP_SPEC.md](docs/phase0/PROCESS_ROADMAP_SPEC.md), [SECURITY_AND_PRIVACY.md](docs/phase0/SECURITY_AND_PRIVACY.md), [UX_DESIGN.md](docs/phase0/UX_DESIGN.md), [DECISIONS.md](docs/phase0/DECISIONS.md) |
| **Phase 0.1** *(binding architecture & security revisions)* | [`docs/phase0.1/`](docs/phase0.1/) | [PHASE0.1_FINAL_REPORT.md](docs/phase0.1/PHASE0.1_FINAL_REPORT.md), [DECISION_CHANGELOG.md](docs/phase0.1/DECISION_CHANGELOG.md), [REVISED_ARCHITECTURE.md](docs/phase0.1/REVISED_ARCHITECTURE.md), [SECURITY_REVIEW.md](docs/phase0.1/SECURITY_REVIEW.md), [UX_REVIEW.md](docs/phase0.1/UX_REVIEW.md), [MVP_SCOPE_REVISION.md](docs/phase0.1/MVP_SCOPE_REVISION.md), [WINDOWS_API_VALIDATION.md](docs/phase0.1/WINDOWS_API_VALIDATION.md) |
| **Phase 1.1** *(Windows feasibility spike & benchmarks)* | [`docs/phase1.1/`](docs/phase1.1/) | [PHASE1.1_FINAL_REPORT.md](docs/phase1.1/PHASE1.1_FINAL_REPORT.md), [PERFORMANCE_REPORT.md](docs/phase1.1/PERFORMANCE_REPORT.md), [KNOWN_LIMITATIONS.md](docs/phase1.1/KNOWN_LIMITATIONS.md), [WINDOWS_API_RESULTS.md](docs/phase1.1/WINDOWS_API_RESULTS.md), [RELATIONSHIP_ENGINE_RESULTS.md](docs/phase1.1/RELATIONSHIP_ENGINE_RESULTS.md), [TAURI_COMMUNICATION_RESULTS.md](docs/phase1.1/TAURI_COMMUNICATION_RESULTS.md) |

---

## Contributing

Contributions that respect ProcessLens's read-only, privacy-first, and architectural boundaries are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

---

## License

Dual-licensed under either of:

- **MIT License** — see [LICENSE-MIT](LICENSE-MIT)
- **Apache License, Version 2.0** — see [LICENSE-APACHE](LICENSE-APACHE)

at your option.

---

## Name Note

"ProcessLens" is also the name of unrelated open-source projects (including an unrelated Android project). **This repository is not affiliated with, endorsed by, or connected to any other project named ProcessLens.**
