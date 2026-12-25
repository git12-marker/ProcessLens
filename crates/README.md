# crates

## Overview
Rust Cargo workspace directory containing the three ProcessLens backend crates: the pure domain library, the native read-only Windows integration crate, and the Tauri 2 desktop application shell.

## Subdirectories & Boundaries
- `app`: [./app/README.md](./app/README.md) - Tauri 2 desktop shell, strict CSP, 10-command capability allowlist, sampler thread, IPC handlers, LRU roadmap cache, and atomic `settings.json` persistence.
- `core`: [./core/README.md](./core/README.md) - Platform-independent `#![forbid(unsafe_code)]` domain crate defining identity, availability/evidence, snapshot diffs, CPU tracking, parent-link classification, `SystemInspector`, and `build_roadmap`.
- `windows`: [./windows/README.md](./windows/README.md) - Read-only Windows `SystemInspector` implementation using ToolHelp, `OpenProcess`, `GetProcessMemoryInfo`, `NtQueryInformationProcess` (optional `class60`), PSAPI, IP Helper tables, SCM, PE version resources, and offline `WinVerifyTrust`.
