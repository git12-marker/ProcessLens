<div align="center">
  <img src="crates/native/icons/128x128.png" alt="ProcessLens logo" width="96" />

# ProcessLens

**See what’s running. Understand why.**

A local-first Windows process explorer with an interactive view of how processes connect.

**v0.1.3-beta** · Windows 10 / 11 (x64) · MIT / Apache-2.0 · Rust + `egui` + `wgpu`

[Explore features](#features) · [Why native Rust](#why-we-rewrote-it-in-native-rust) · [Build locally](#build-locally) · [Architecture](#architecture) · [Documentation](#documentation)

</div>

---

## Overview

When a process catches your eye, ProcessLens helps you explore its context. Start with the live process table, select a row, and open the **Process Graph** to see its reported ancestry, children, loaded modules, network endpoints, and hosted services in one place.

Each relationship includes a status and a **Why?** panel with its source and limits. When Windows can’t provide a field, ProcessLens shows the reason alongside the available information.

## Features

### Process Explorer

- Browse a live, sortable table with name, PID, PPID, CPU, memory, and start time.
- Search by name, PID, or executable path. Switch between a flat list and a tree view, or filter with quick filters.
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
- Expand resource groups to preview loaded modules, network endpoints, and hosted services. Inspect the full lists in the virtualized side inspector.
- Use **Outline** view for a keyboard- and screen-reader-friendly list of the same graph.
- The whole app shares a dark and a light theme with blue focus accents, rounded cards, pill controls, mono labels, and a quiet dot grid in the graph.

<p align="center">
  <img src="docs/graph-reactflow-app-dark.png" alt="Process Graph preview with sample data in the dark theme" width="49%" />
  <img src="docs/graph-reactflow-app-light-theme.png" alt="Process Graph preview with sample data in the light theme" width="49%" />
</p>

### Built for everyday use

ProcessLens includes light, dark, and system themes, transactional settings (`Save` / `Cancel` with live visual preview), a built-in glossary, and AccessKit accessibility support. It inspects processes read-only on your local machine (storing only local UI preferences in `%APPDATA%\app.processlens.desktop\settings.json`), with no accounts, telemetry, or background updater.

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

You’ll need Windows 10 22H2 or Windows 11 on x64, Rust stable with the MSVC toolchain (`x86_64-pc-windows-msvc`), and Visual Studio Build Tools with the C++ workload (no Node.js or WebView2 Runtime required).

From the repository root, run the workspace checks and build the release executable:

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p processlens-native --release
```

The standalone release executable is written to `target\release\processlens-native.exe` and opens directly as a Windows GUI app without a console window.

### Cross-platform core checks

On Linux or macOS, you can check and test the platform-independent core crate with Rust stable, `rustfmt`, and `clippy`:

```sh
cargo fmt --check
cargo clippy -p processlens-core --all-targets -- -D warnings
cargo test -p processlens-core
```

## Architecture

The Cargo workspace is pure Rust and splits domain logic, Windows inspection, and the native desktop UI into three crates:

```mermaid
flowchart LR
    NATIVE["crates/native<br/>egui / eframe / wgpu UI, sampler, settings"]
    CORE["crates/core<br/>Models, layout, rules, diffs"]
    WIN["crates/windows<br/>Read-only Win32/NT inspection"]
    NATIVE --> CORE
    NATIVE --> WIN
```

| Location | Responsibility |
| --- | --- |
| [`crates/core`](crates/core/) | Platform-independent models (`#![forbid(unsafe_code)]`), Explorer projections, deterministic graph layout, relationship rules, and snapshot diffs |
| [`crates/windows`](crates/windows/) | Read-only Win32/NT `SystemInspector`, offline `WinVerifyTrust`, strict-provenance PE metadata parsing, and bounded LRU caches |
| [`crates/native`](crates/native/) | Native `eframe`/`egui` + `wgpu` (DX12) desktop app, custom Process Graph canvas, reactive sampler, cancellable worker, and atomic local `settings.json` persistence |

### Performance snapshot

See [Why we rewrote it in native Rust](#why-we-rewrote-it-in-native-rust) above and the [native vs. Tauri benchmark report](docs/benchmarks/native-egui-vs-tauri.md) for current `v0.1.3-beta` measurements (the historical Tauri baseline is preserved in the [Phase 1.1 performance report](docs/phase1.1/PERFORMANCE_REPORT.md)).

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `/` or `Ctrl+F` | Focus search |
| `Ctrl+R` | Pause or resume live updates |
| `Ctrl+Enter` | Open the graph for the selected process |
| `Esc` | Clear the graph highlight, close the active panel/modal, or return to Explorer |
| `W` | Open the selected graph item’s **Why?** panel |
| `?` | Show keyboard shortcuts |
| `Arrow keys` or `Tab` | Navigate items |
| `Enter` | Select item or toggle resource group |
| `Alt+Left` or `Backspace` | Go back in Process Graph history |
| `R` | Recenter the graph on the selected process |
| `+` / `-` | Zoom in or out |
| `0` | Fit the whole graph in view |

## Known limitations

- **Beta release (`v0.1.3-beta`)**: First release of the native Rust engine; please report rendering, input, or GPU adapter issues.
- Windows limits access to some processes in a standard-user session. Fields may appear as **Not visible**.
- Parent information is reported by Windows and may be incomplete. The graph labels inferred links and explains the reason.
- Monitoring uses periodic snapshots from the time the app starts. Very short-lived processes can appear and exit between samples.
- Signature checks cover embedded Authenticode signatures in `v0.1.3-beta`. Catalog signatures are outside this release’s scope.
- CPU percentages use total logical processor capacity and may differ from Task Manager’s display.

The [known limitations log](docs/phase1.1/KNOWN_LIMITATIONS.md) has more detail.

## Roadmap

| Release | Status | Highlights |
| --- | --- | --- |
| **v0.1.3-beta** | Current | Standalone native Rust (`egui` / `wgpu`) engine rewrite and Windows PE metadata hardening |
| **v0.1.2** | Previous | Process Graph relationship highlighting (final Tauri/Svelte release, archived in `ProcessLens-Legacy`) |
| **v0.1.1** | Previous | Graph controls and app-wide theme refresh |
| **v0.2** | Planned | Filters, command palette, expanded process details, export, and sparklines |
| **v0.3** | Planned | Session timeline and additional opt-in capabilities |

Plans may change as the project develops.

## Global Invariants

- **No `unsafe` in domain core** — `crates/core/src/lib.rs` (`#![forbid(unsafe_code)]`) keeps OS calls, threads, and I/O out of `processlens-core`.
- **Explicit unavailability & composite identity** — `Field<T>` represents missing values as `Field::Unavailable(UnavailableReason)` rather than silent defaults; `ProcessKey::id` formats composite keys as `{pid}:{creationTimeMs ?? 'unknown'}` to prevent PID-reuse confusion.
- **Read-only handle rights & offline signatures** — `crates/windows` opens processes read-only (`bInheritHandle = false`, limited query rights), verifies signatures offline-only (`WTD_CACHE_ONLY_URL_RETRIEVAL`, `WTD_UI_NONE`, `WTD_REVOCATION_CHECK_NONE`), and validates PE version-resource bounds before reading.
- **Zero polling on baseline tick & zero idle repaints** — `WindowsInspector::sample_processes` performs no heavy enrichment calls during periodic ticks, and when paused the sampler blocks with `0.000%` steady-state CPU and `0` repaints/s.
- **Atomic local settings** — `crates/native/src/persistence.rs` writes `%APPDATA%\app.processlens.desktop\settings.json` atomically (`ReplaceFileW` / `MoveFileExW`) and stays schema-compatible with `v0.1.2`.

## System Verification

- Run all Rust tests: `cargo test --workspace`
- Run formatting & lints: `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`
- Build native release binary: `cargo build -p processlens-native --release`

## Documentation

Start with the material that fits what you’re looking for.

- [Native vs. Tauri benchmark report](docs/benchmarks/native-egui-vs-tauri.md) and [native parity checklist](docs/benchmarks/native-parity-checklist.md)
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
