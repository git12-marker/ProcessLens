<div align="center">
  <img src="crates/native/icons/128x128.png" alt="ProcessLens logo" width="96" />

# ProcessLens

**See what’s running. Understand why.**

A local-first Windows process explorer with an interactive view of how processes connect.

[![Version](https://img.shields.io/badge/version-0.1.2-2563eb?style=flat-square)](https://github.com/git12-marker/ProcessLens)
[![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4?style=flat-square)](#build-locally)
[![License](https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-16836b?style=flat-square)](#license)
[![Stack](https://img.shields.io/badge/Rust%20%2B%20Tauri%202%20%2B%20Svelte%205-253247?style=flat-square)](#architecture)

[Explore features](#features) · [Build locally](#build-locally) · [Architecture](#architecture) · [Documentation](#documentation)

</div>

---

## Overview

When a process catches your eye, ProcessLens helps you explore its context. Start with the live process table, select a row, and open the **Process Graph** to see its reported ancestry, children, loaded modules, network endpoints, and hosted services in one place.

Each relationship includes a status and a **Why?** panel with its source and limits. When Windows can’t provide a field, ProcessLens shows the reason alongside the available information.

## Features

### Process Explorer

- Browse a live, sortable table with name, PID, PPID, CPU, memory, and start time.
- Search by name, PID, or executable path. Switch between a flat list and a tree view.
- Pause updates, refresh on demand, or choose a monitoring interval.
- Open the details panel for a selected process. If it exits, its last observed details remain visible until you change the selection.
- Hide sensitive values when sharing your screen.

### Process Graph

- Follow the origin and children of a selected process, then recenter on a related process.
- Hover a card to highlight its visible ancestors, descendants, and connecting links. Click a card to keep its relationships highlighted, then press **Esc** or click the canvas background to clear the highlight; unrelated cards and links stay visible but dimmed.
- Pan, zoom, reset, fit, and lock the canvas. Use the overview map to see the whole graph and move the view with a click or drag.
- Right-click a card for quick actions: make it the focus, expand or collapse resource groups, center it in view, or open **Why?**.
- Select a card to show a small toolbar with **Focus**, **Expand** or **Collapse**, and **Why** actions.
- Hover an edge to see its label and state. Click an edge to open **Why?**.
- Expand resource groups to preview loaded modules, network endpoints, and hosted services. Inspect the full lists in the side panel.
- Use **Outline** view for a keyboard- and screen-reader-friendly list of the same graph.
- The whole app shares a dark and a light theme with blue focus accents, rounded cards, pill controls, mono labels, and a quiet dot grid in the graph.

<p align="center">
  <img src="docs/graph-reactflow-app-dark.png" alt="Process Graph preview with sample data in the dark theme" width="49%" />
  <img src="docs/graph-reactflow-app-light-theme.png" alt="Process Graph preview with sample data in the light theme" width="49%" />
</p>

### Built for everyday use

ProcessLens includes light, dark, and system themes, a built-in glossary, and configurable display preferences. It inspects processes read-only on your local machine (storing only local UI preferences in `settings.json`), with no accounts, telemetry, or background updater.

See [SECURITY.md](SECURITY.md) for the project’s privacy and security details.

## Why we rewrote it in native Rust

ProcessLens originally shipped with a Tauri 2 + Svelte frontend (now archived separately as `ProcessLens-Legacy`). It worked, and the Rust backend itself was light (~28–30 MB), but WebView2 wasn’t. Just keeping the Explorer window open meant seven extra `msedgewebview2.exe` processes and around 450 MB of RAM—which felt wrong for a tool you open specifically to figure out what is eating your machine’s resources.

In `v0.1.3-beta`, we replaced the HTML/WebView2 layer with a native Rust UI built on `egui`, `eframe`, and `wgpu` (DirectX 12). Everything now runs inside a single executable, with no browser runtime, no Node/JS frontend, and no IPC bridge serializing snapshots back and forth.

### How it affected performance

Measured side-by-side on Windows 11 x64 (Intel N150, 4 logical cores, ~265 live processes in Explorer view; full methodology in [the native vs. Tauri benchmark report](docs/benchmarks/native-egui-vs-tauri.md)):

| Metric | Native `v0.1.3-beta` | Legacy Tauri `v0.1.2` |
| --- | ---: | ---: |
| Running processes (release) | **1** | 8 (1 app + 7 WebView2) |
| Working set (live 1 s) | **143.48 MB** | 453.32 MB (−66%) |
| Private memory (live 1 s) | **129.34 MB** | 215.45 MB (−39%) |
| CPU at 1 s refresh (4 cores) | **0.452%** | 1.318% |
| CPU at 500 ms refresh (4 cores) | **0.724%** | 2.999% (4.1× lower) |
| Paused idle CPU / repaints | **0.000% / 0 repaints/s** | 0.672% |
| Cold start to first painted table | **484.4 ms** median | — |

It isn’t tiny like a bare Win32 GDI utility—GPU-backed rendering through `wgpu` still holds ~143 MB of working set—but cutting total memory by two-thirds, dropping idle CPU to literally zero when paused, and getting down to a single process makes a noticeable difference on lower-RAM laptops.

## Build locally

### Windows

You’ll need Windows 10 22H2 or Windows 11 on x64, Rust stable with the MSVC toolchain, Visual Studio Build Tools with the C++ workload, Node.js 22 or newer, and Microsoft Edge WebView2 Runtime.

From the repository root, install and check the frontend, then check the Rust workspace.

```powershell
Set-Location ui
npm ci
npm run check
npm test
npm run build
Set-Location ..

cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

To build the desktop executable without an installer bundle, run the following after the frontend build.

```powershell
Set-Location crates/app
..\..\ui\node_modules\.bin\tauri.cmd build --no-bundle
Set-Location ../..
```

The release executable is written to `target\release\processlens.exe`.

### Cross-platform checks

On Linux or macOS, you can check the Rust core and frontend with Rust stable, `rustfmt`, `clippy`, and Node.js 22 or newer.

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

## Architecture

The Rust workspace separates domain logic, Windows integration, and the desktop shell. The Svelte frontend owns the interactive views and graph layout.

```mermaid
flowchart LR
    UI["Svelte + TypeScript<br/>Explorer and Process Graph"]
    APP["Tauri desktop app<br/>Commands, settings, live updates"]
    CORE["Rust core<br/>Models and relationships"]
    WIN["Windows integration<br/>Native system data"]
    UI <--> APP
    APP --> CORE
    APP --> WIN
```

| Location | Responsibility |
| --- | --- |
| [`crates/core`](crates/core/) | Platform-independent models, relationship rules, and snapshot differences |
| [`crates/windows`](crates/windows/) | Native Windows integration |
| [`crates/app`](crates/app/) | Tauri lifecycle, commands, sampling, and local settings |
| [`ui`](ui/) | Svelte views, state stores, TypeScript graph layout, and frontend tests |

The core builds a semantic graph model. The frontend’s [layout module](ui/src/lib/roadmap/layout.ts) turns it into consistent node positions and connections.

### Performance snapshot

See [Why we rewrote it in native Rust](#why-we-rewrote-it-in-native-rust) above and the [native vs. Tauri benchmark report](docs/benchmarks/native-egui-vs-tauri.md) for current `v0.1.3-beta` numbers (the historical Tauri baseline is kept in the [Phase 1.1 performance report](docs/phase1.1/PERFORMANCE_REPORT.md)).

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `/` or `Ctrl+F` | Focus search |
| `Ctrl+R` | Pause or resume live updates |
| `Ctrl+Enter` | Open the graph for the selected process |
| `Esc` | Clear the graph highlight, close the active panel, or return to Explorer |
| `W` | Open the selected graph item’s **Why?** panel |
| `?` | Show keyboard shortcuts |
| `Arrow keys` or `Tab` | Navigate items |
| `Enter` | Select item or toggle resource group |
| `Alt+Left` or `Backspace` | Go back in Process Graph history |
| `R` | Recenter the graph on the selected process |
| `+` / `-` | Zoom in or out |
| `0` | Fit the whole graph in view |

## Known limitations

- Windows limits access to some processes in a standard-user session. Fields may appear as **Not visible**.
- Parent information is reported by Windows and may be incomplete. The graph labels inferred links and explains the reason.
- Monitoring uses periodic snapshots from the time the app starts. Very short-lived processes can appear and exit between samples.
- Signature checks cover embedded signatures in v0.1.3-beta. Catalog signatures are outside this release’s scope.
- CPU percentages use total logical processor capacity and may differ from Task Manager’s display.

The [known limitations log](docs/phase1.1/KNOWN_LIMITATIONS.md) has more detail.

## Roadmap

| Release | Status | Highlights |
| --- | --- | --- |
| **v0.1.3-beta** | Current | Native Rust (`egui` / `wgpu`) engine rewrite |
| **v0.1.2** | Previous | Process Graph relationship highlighting |
| **v0.1.1** | Previous | Graph controls and app-wide theme refresh |
| **v0.2** | Planned | Filters, command palette, expanded process details, export, and sparklines |
| **v0.3** | Planned | Session timeline and additional opt-in capabilities |

Plans may change as the project develops.

## Subdirectories & System Boundaries

- `crates`: [./crates/README.md](./crates/README.md) - Rust Cargo workspace grouping `crates/app` (Tauri 2 shell, 10 IPC commands, sampler thread, LRU cache, `settings.json`), `crates/core` (`#![forbid(unsafe_code)]` domain models, diffs, relationship rules, `build_roadmap`), and `crates/windows` (read-only Win32/NT `SystemInspector`, offline `WinVerifyTrust`, bounded LRU caches).
- `ui`: [./ui/README.md](./ui/README.md) - Svelte 5 + TypeScript + Vite frontend (`processlens-ui` v`0.1.2`) containing Explorer, HTML+SVG Process Graph, Outline view, `Why?` panel, settings/shortcuts/glossary overlays, reactive stores, and Tauri IPC wrappers with browser mock fallback.

## Global Invariants

- **No `unsafe` in domain core** — `[crates/core/src/lib.rs:#![forbid(unsafe_code)]]` keeps OS calls, threads, and I/O out of `processlens-core` (depends only on `serde` and `thiserror`).
- **Explicit unavailability & composite identity** — `[crates/core/src/availability.rs:Field<T>]` represents missing values as `Field::Unavailable(UnavailableReason)` rather than silent defaults; `[crates/core/src/identity.rs:ProcessKey::id]` and `[ui/src/lib/types.ts:processKeyId]` both format keys as `{pid}:{creationTimeMs ?? 'unknown'}`.
- **Read-only handle rights & offline signatures** — `[crates/windows/src/handle.rs:open_process_checked]` sets `bInheritHandle = false` and exposes only `PROCESS_QUERY_LIMITED_INFORMATION` and `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`; `[crates/windows/src/lib.rs:WindowsInspector::verify_signature]` never accepts caller-supplied file paths; `[crates/windows/src/signature.rs:WTD_CACHE_ONLY_URL_RETRIEVAL]` enforces offline-only `WinVerifyTrust` with `WTD_UI_NONE` and `WTD_REVOCATION_CHECK_NONE`.
- **Zero polling on baseline tick** — `[crates/windows/src/lib.rs:WindowsInspector::sample_processes]` performs no enrichment calls (`cmdline`, `token`, `modules`, `network`, `services`, `signature`); `[crates/app/src/state.rs:sampler_loop]` blocks on a condvar while paused or when `interval_ms` is `None`.
- **Strict desktop security boundary** — `[crates/app/build.rs:main]` and `[crates/app/capabilities/default.json:permissions]` enforce an exact 10-command allowlist scoped to window `"main"` with zero core/plugin permissions; `[crates/app/tauri.conf.json:app.withGlobalTauri]` is `false`, and `security.csp` restricts connections to `ipc:` and `http://ipc.localhost`.
- **Validated & bounded state** — `[crates/app/src/dto.rs:validate_refresh_interval]` bounds intervals to `500..=60_000` ms and `ancestor_depth` to `3..=10`; `[crates/core/src/roadmap.rs:RoadmapOptions::sanitized]` clamps `ancestor_depth` to `1..=32` and `max_children` to `1..=24`; `[crates/app/src/roadmap_service.rs:ROADMAP_LRU_CAP]` caps cached graphs at `10`; `[crates/windows/src/lib.rs:FILE_CACHE_CAPACITY]` and `DETAIL_CACHE_CAPACITY` cap caches at `2_000` and `512`.

## Global Side Effects

- **Background sampling & IPC streaming** — `[crates/app/src/main.rs:main]` spawns and joins the single `"processlens-sampler"` thread on app start/exit, streaming `TickDiffDto` payloads over `tauri::ipc::Channel` (`[crates/app/src/state.rs:sampler_loop]`).
- **Read-only OS inspection** — `[crates/windows/src/lib.rs:WindowsInspector]` invokes read-only Win32/NT APIs (`CreateToolhelp32Snapshot`, `OpenProcess`, `GetProcessTimes`, `QueryFullProcessImageNameW`, `GetProcessMemoryInfo`, `NtQueryInformationProcess` class 60 when `class60` is enabled, `EnumProcessModulesEx`, `GetExtendedTcpTable`/`GetExtendedUdpTable`, `EnumServicesStatusExW`/`QueryServiceConfigW`, `WinVerifyTrust`, `GetFileVersionInfoW`, `OpenProcessToken`/`LookupAccountSidW`).
- **Local settings persistence** — `[crates/app/src/settings.rs:save_to_path]` and `reset_at_path` atomically write or delete `<app_config_dir>/settings.json` (fallback `<temp_dir>/processlens/settings.json`).
- **Browser/DOM state** — `[ui/src/lib/stores/settings.svelte.ts:applyDomAttributes]` updates `document.documentElement.dataset.{theme,density,reducedMotion}`; `[ui/src/components/ExplorerDetails.svelte:copyValue]` and `ProcessGraphInspector.svelte:copyValue` write raw values to `navigator.clipboard`; `[ui/src/lib/ipc.ts:subscribeTicks]` falls back to `window.setInterval` with in-memory `mockData.ts` outside Tauri.

## System Verification

- Run (Rust workspace): `cargo test --workspace`
- Run (Rust formatting & lints): `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`
- Run (UI checks, tests & build, in `ui/`): `npm run check && npm test && npm run build`

## Documentation

Start with the material that fits what you’re looking for.

- [Project overview](docs/phase0/PROJECT_OVERVIEW.md) and [product requirements](docs/phase0/PRODUCT_REQUIREMENTS.md)
- [Architecture decisions](docs/phase0.1/DECISION_CHANGELOG.md) and [revised architecture](docs/phase0.1/REVISED_ARCHITECTURE.md)
- [Phase 1.1 report](docs/phase1.1/PHASE1.1_FINAL_REPORT.md) and [performance report](docs/phase1.1/PERFORMANCE_REPORT.md)
- [Changelog](CHANGELOG.md) for the release history
- [Contribution guide](CONTRIBUTING.md) and [security policy](SECURITY.md)

The [docs directory](docs/) also contains the historical planning and review documents.

## Contributing

Contributions are welcome. Read the [contribution guide](CONTRIBUTING.md) for the project’s workflow and expectations before opening a pull request.

## License

ProcessLens is available under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option.

<sub>This project is independent of other projects using the name ProcessLens.</sub>
