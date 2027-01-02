<div align="center">
  <img src="crates/native/icons/128x128.png" alt="ProcessLens logo" width="96" />

# ProcessLens

**A native Windows workspace for exploring running processes.**

Browse live activity, follow process relationships, and inspect the context behind each connection.

[![Version](https://img.shields.io/badge/version-0.2.0--alpha.1-397cf6?style=flat-square)](CHANGELOG.md)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-0078d4?style=flat-square)](#build-locally)
[![Rust](https://img.shields.io/badge/Rust-egui%20%2B%20wgpu-253247?style=flat-square)](#how-it-works)
[![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-16836b?style=flat-square)](#license)

[Features](#features) · [Performance](#performance) · [Build locally](#build-locally) · [Architecture](#how-it-works) · [Documentation](#documentation)

</div>

---

## Features

### Process Explorer

- Browse a live, sortable table of process names, IDs, CPU usage, memory, and start times.
- Search by name, PID, or executable path. Switch between list and tree views or use quick filters.
- Inspect subtle **`Σ` Tree Totals** beside parent rows in Tree mode (toggleable via **Σ Tree totals**), keeping individual values visible, marking incomplete totals, keeping **Private WS** and **Working Set** separate, and labeling filtered results as visible-family subtotals.
- View compact **CPU** and **Private WS / Working Set** sparklines in Explorer Details (`60`-sample session window, actual elapsed time, current/peak readouts, explicit gaps for unavailable samples, and **`Collecting…`** until two samples exist).
- Pause, refresh, or adjust the monitoring interval.
- Inspect a selected process and retain its last observed details after it exits.
- Hide sensitive values when sharing your screen.

### Snapshot Comparison & Process History *(v0.2.0-alpha.1, session-only)*

- **Compare**: capture up to `8` immutable in-memory snapshots (`4,000` total records cap) plus an automatic `Launch` baseline, rename/delete/swap snapshots, and compare against another snapshot or `Live` with signed deltas, simultaneous change flags, and strictly separate **Private WS** and **Working Set** summaries.
- **History**: track observed appearances, exits, PID reuses, and topology changes (`1,000`-event ring buffer) without flooding launch processes, pause the displayed feed independently of background recording, filter/search with masked paths, open live processes in Graph, and inspect last-observed exited snapshots.

### Process Graph

- Follow reported ancestry and children, then focus on a related process.
- Highlight a card’s visible ancestors, descendants, and connecting edges with a hover or click.
- Read labels cleanly across zoom levels with `Full`, `Compact`, and `Overview` rendering modes and unscaled hover callout tooltips.
- Expand modules, network endpoints, and services into previews. Open the side inspector for the full lists.
- Pan, zoom, fit, and lock the canvas. Navigate the overview map with a click or drag.
- Open **Why?** for the source and limits of a relationship. Use **Outline** for a keyboard- and screen-reader-friendly view.

### Desktop experience

- Choose a light, dark, or system theme.
- Preview settings and apply them with **Save** or discard them with **Cancel**.
- Use the built-in glossary and keyboard shortcuts.
- Keep preferences on your machine. ProcessLens runs without accounts, telemetry, or a background updater.

<p align="center">
  <img src="docs/native-explorer-dark.png" alt="ProcessLens v0.1.3 native Explorer baseline in the dark theme (demo data)" width="49%" />
  <img src="docs/native-explorer-light.png" alt="ProcessLens v0.1.3 native Explorer baseline in the light theme (demo data)" width="49%" />
</p>

<details>
<summary>Earlier interface previews</summary>

These screenshots show the legacy Tauri Process Graph interface in dark and light themes. The current release uses the native Rust interface shown above.

<p align="center">
  <img src="docs/graph-reactflow-app-dark.png" alt="Legacy Process Graph preview in the dark theme" width="49%" />
  <img src="docs/graph-reactflow-app-light-theme.png" alt="Legacy Process Graph preview in the light theme" width="49%" />
</p>

</details>

## Performance

The native `v0.2.0-alpha.1` interface uses `egui`, `eframe`, and `wgpu` with DirectX 12. The app runs as a single executable without a WebView2 runtime. All `v0.2.0` analysis stores (snapshots, history events, sparkline series) are strictly session-only and bounded in memory.

The following measurements come from a Windows 11 x64 system with an Intel N150, four logical cores, and approximately 265 live processes in Explorer.

| Metric | Native v0.1.3-beta | Legacy Tauri v0.1.2 |
| --- | ---: | ---: |
| Running processes | 1 | 8 |
| Working set at 1 s refresh | 143.48 MB | 453.32 MB |
| Private memory at 1 s refresh | 129.34 MB | 215.45 MB |
| CPU at 1 s refresh | 0.452% | 1.318% |
| CPU at 500 ms refresh | 0.724% | 2.999% |
| Paused idle CPU | 0.000% | 0.672% |

See the [benchmark report](docs/benchmarks/native-egui-vs-tauri.md) for the setup, methodology, and full results. Measurements will vary by machine and workload.

## Build locally

### Windows

Install Rust stable with the `x86_64-pc-windows-msvc` toolchain and Visual Studio Build Tools with the C++ workload. The native build requires no Node.js or WebView2 runtime.

From the repository root, run

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p processlens-native --release
```

Open `target\release\processlens-native.exe` to launch the desktop app.

### Core checks on Linux or macOS

```sh
cargo fmt --check
cargo clippy -p processlens-core --all-targets -- -D warnings
cargo test -p processlens-core
```

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `/` or `Ctrl+F` | Focus search |
| `ArrowUp` / `ArrowDown` + `Enter` | Move through Process Graph search matches and reveal the active match |
| `Ctrl+R` | Pause or resume updates |
| `Ctrl+Enter` | Open the selected process in the graph |
| `Esc` | Clear a highlight, close a panel, or return to Explorer |
| `W` | Open **Why?** for the selected graph item |
| `?` | Show keyboard shortcuts |
| `Arrow keys` or `Tab` | Navigate items |
| `ArrowLeft` / `ArrowRight` / `Home` / `End` | Switch tabs when an Inspector tab is focused |
| `Enter` | Select an item or toggle a resource group |
| `Shift+F10` or `ContextMenu` | Open the card context menu on a focused graph node |
| `Alt+Left` or `Backspace` | Go back in graph history |
| `R` | Recenter on the selected process |
| `+` or `-` | Zoom in or out |
| `0` | Fit the graph in view |

## How it works

The workspace contains three Rust crates. The native app uses the shared models and layout logic in `core` and Windows-specific inspection in `windows`.

```mermaid
flowchart LR
    Native["crates/native<br/>Desktop UI and sampler"]
    Core["crates/core<br/>Models, layout and diffs"]
    Windows["crates/windows<br/>Windows inspection"]
    Native --> Core
    Native --> Windows
    Windows --> Core
```

| Crate | Responsibility |
| --- | --- |
| [`core`](crates/core/) | Platform-independent models, Explorer views, graph layout, and snapshot diffs |
| [`windows`](crates/windows/) | Windows process inspection and bounded caches |
| [`native`](crates/native/) | Desktop UI, graph canvas, sampling, and local settings |

## What to expect

- Windows may limit access to some processes. Unavailable fields appear as **Not visible**.
- Parent information comes from Windows and can be incomplete. The graph explains inferred relationships.
- Periodic sampling can miss processes that start and exit between samples.
- CPU percentages use total logical processor capacity and may differ from Task Manager.

See the [known limitations log](docs/KNOWN_LIMITATIONS.md) for more detail.

## Documentation

- [Changelog](CHANGELOG.md) · Release history
- [Native parity checklist](docs/benchmarks/native-parity-checklist.md) · Native interface work
- [Architecture decisions](docs/phase0.1/DECISION_CHANGELOG.md) · Project design history
- [Project overview](docs/phase0/PROJECT_OVERVIEW.md) · Original product goals
- [Contribution guide](CONTRIBUTING.md) · Development workflow
- [Security policy](SECURITY.md) · Project reporting information

The [docs directory](docs/) also contains historical planning and review documents.

## Contributing

Read the [contribution guide](CONTRIBUTING.md) before opening a pull request.

## License

ProcessLens is available under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option.

<div align="center">
  <sub>Independent of other projects using the name ProcessLens.</sub>
</div>
