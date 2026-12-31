# Contributing to ProcessLens

ProcessLens is a native Windows process explorer built with Rust, `egui`, `eframe`, and `wgpu`. Contributions are welcome.

## Workspace

| Path | Responsibility |
| --- | --- |
| [`crates/core`](crates/core/) | Platform-independent models, snapshot diffs, relationship rules, and graph layout |
| [`crates/windows`](crates/windows/) | Windows-specific process inspection |
| [`crates/native`](crates/native/) | Native desktop UI, sampling, graph canvas, and local settings |

The core crate keeps platform I/O outside its domain logic. The native app uses the shared models and the Windows integration crate.

The [architecture decisions](docs/phase0.1/DECISION_CHANGELOG.md) and [native parity checklist](docs/benchmarks/native-parity-checklist.md) record earlier design decisions and the native migration.

## Development setup

For the full Windows build, install Rust stable with the MSVC toolchain, `rustfmt`, and `clippy`, plus Visual Studio Build Tools with the C++ workload.

Run the workspace checks from the repository root on Windows.

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p processlens-native --release
```

The release executable is written to `target\release\processlens-native.exe`. The native app does not require Node.js or WebView2.

For platform-independent core checks on Linux or macOS, run

```sh
cargo fmt --check
cargo clippy -p processlens-core --all-targets -- -D warnings
cargo test -p processlens-core
```

The [CI workflow](.github/workflows/ci.yml) runs the core checks on Ubuntu and workspace checks on Windows.

## Pull requests

- Keep each pull request focused and explain the behavior that changed.
- Add or update tests for changes to domain logic, graph layout, or UI behavior.
- Run the relevant checks and include the results in the pull request.
- Update the README, changelog, or other relevant guides when behavior, commands, or shortcuts change.
- Explain the reason for any new dependency.

## Reporting issues

For bugs, include the ProcessLens version, Windows build, steps to reproduce, and relevant screenshots or logs. Redact sensitive values before sharing.

For larger features, open an issue first to discuss the proposal. For security reports, follow [SECURITY.md](SECURITY.md).

## License

By contributing, you agree that your contributions are licensed under both [MIT](LICENSE-MIT) and [Apache-2.0](LICENSE-APACHE).
