# Native desktop app

`processlens-native` is the desktop executable. It uses `egui` and `eframe` for the interface and `wgpu` for rendering.

## Source layout

| Location | Responsibility |
| --- | --- |
| [`src/main.rs`](src/main.rs) | Application entry point |
| [`src/app.rs`](src/app.rs) | Desktop application state and coordination |
| [`src/backend.rs`](src/backend.rs) | Sampling and app-facing data |
| [`src/views/`](src/views/) | Explorer, Process Graph, inspector, Outline, and shared views |
| [`src/theme.rs`](src/theme.rs) | Visual themes |
| [`src/shortcuts.rs`](src/shortcuts.rs) | Keyboard shortcuts |
| [`src/persistence.rs`](src/persistence.rs) | Local settings |
| [`src/demo_mock.rs`](src/demo_mock.rs) | Sample data for the desktop interface |

## Build and test

From the repository root on Windows

```powershell
cargo test -p processlens-native
cargo build -p processlens-native --release
```

The release executable is written to `target\release\processlens-native.exe`. See [CONTRIBUTING.md](../../CONTRIBUTING.md) for workspace checks and prerequisites.
