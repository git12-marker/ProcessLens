# ProcessLens workspace crates

The Cargo workspace contains three Rust crates.

| Crate | Role |
| --- | --- |
| [`processlens-core`](core/) | Platform-independent models, snapshot diffs, relationship rules, and graph layout |
| [`processlens-windows`](windows/) | Windows-specific process inspection |
| [`processlens-native`](native/) | Native desktop UI, sampling, and local settings |

The native app uses the shared core models and the Windows integration crate. See the [root README](../README.md#how-it-works) for the architecture overview and [CONTRIBUTING.md](../CONTRIBUTING.md) for development commands.
