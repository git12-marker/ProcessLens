<div align="center">
  <img src="crates/app/icons/128x128.png" alt="ProcessLens logo" width="96" />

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

ProcessLens includes light, dark, and system themes, a built-in glossary, and configurable display preferences. It runs locally as a read-only desktop app, with no accounts, telemetry, or background updater.

See [SECURITY.md](SECURITY.md) for the project’s privacy and security details.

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

The [Phase 1.1 performance report](docs/phase1.1/PERFORMANCE_REPORT.md) records a release-build baseline on a Windows 11 laptop with an Intel N150 and 7.75 GB RAM.

| Measurement | Reported result |
| --- | --- |
| Median sample time, 274 processes | ~29.4 ms |
| Typical update payload | ~10 KB |
| Backend graph build time | 156–289 µs |
| Rust backend working set at a 1 s interval | ~30 MB |

Results depend on the machine, process count, and refresh interval. The report includes the methodology and measurement limits.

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
| `Enter` | Select or recenter on the focused item |
| `R` | Recenter the graph on the selected process |
| `+` / `-` | Zoom in or out |
| `0` | Fit the whole graph in view |

## Known limitations

- Windows limits access to some processes in a standard-user session. Fields may appear as **Not visible**.
- Parent information is reported by Windows and may be incomplete. The graph labels inferred links and explains the reason.
- Monitoring uses periodic snapshots from the time the app starts. Very short-lived processes can appear and exit between samples.
- Signature checks cover embedded signatures in v0.1.0. Catalog signatures are outside this release’s scope.
- CPU percentages use total logical processor capacity and may differ from Task Manager’s display.

The [known limitations log](docs/phase1.1/KNOWN_LIMITATIONS.md) has more detail.

## Roadmap

| Release | Status | Highlights |
| --- | --- | --- |
| **v0.1.2** | Current | Process Graph relationship highlighting |
| **v0.1.1** | Previous | Graph controls and app-wide theme refresh |
| **v0.2** | Planned | Filters, command palette, expanded process details, export, and sparklines |
| **v0.3** | Planned | Session timeline and additional opt-in capabilities |

Plans may change as the project develops.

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
