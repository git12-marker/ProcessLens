# Contributing to ProcessLens

Thank you for your interest in contributing to ProcessLens. This project is a privacy-first, read-only Windows process explorer and relationship roadmap built with Rust, Tauri 2, Svelte 5, TypeScript, and Cytoscape.js.

## Guiding Principles

Before proposing code or features, keep these invariants in mind:

- **Read-only & non-admin by default:** Never add process termination, suspension, memory writes, privilege elevation, or `SeDebugPrivilege` to v0.1.x.
- **No network requests, no telemetry:** Do not add HTTP clients, analytics SDKs, remote assets, web fonts, or updater plugins.
- **Honest partial data:** Access denial is normal for a standard Windows user. Never fake missing fields as `0` or empty strings — map errors explicitly to `UnavailableReason`.
- **Small dependency footprint:** Prefer the standard library and existing crates/packages. Any new dependency must include a short justification (license, maintenance, install scripts) in the PR description.

---

## Repository Structure & Crate Boundaries

ProcessLens enforces a strict three-crate Rust workspace ([ADR-023](docs/phase0.1/DECISION_CHANGELOG.md)):

| Path | Package | Allowed | Forbidden |
|---|---|---|---|
| `crates/core` | `processlens-core` | Pure domain types, `ProcessKey`, `Field<T>`, confidence/tree rules, semantic `RoadmapModel`, diffing, `serde`, `thiserror` | `windows` crate, `unsafe`, Tauri, threads, filesystem/network I/O |
| `crates/windows` | `processlens-windows` | `windows` crate, `processlens-core`, read-only Win32 calls, bounded caches | `sysinfo`, Tauri, UI logic, settings |
| `crates/app` | `processlens-app` | `processlens-core`, `processlens-windows`, `tauri`, `serde`, `serde_json` | Direct `windows` calls, Tauri shell/fs/http/updater plugins |
| `ui` | `processlens-ui` | Svelte 5, TypeScript, Vite, Cytoscape.js (`preset` layout), `@tauri-apps/api`, Vitest | `withGlobalTauri`, raw HTML sinks for OS strings, remote URLs |

### Key Architecture Decisions to Follow

Full rationale lives in [docs/phase0.1/DECISION_CHANGELOG.md](docs/phase0.1/DECISION_CHANGELOG.md) and [docs/phase0.1/REVISED_ARCHITECTURE.md](docs/phase0.1/REVISED_ARCHITECTURE.md):

- **ADR-014:** Pure native Windows APIs via Microsoft's `windows` crate — **do not reintroduce `sysinfo`**.
- **ADR-015:** Deterministic Roadmap layout lives in TypeScript (`ui/src/lib/roadmap/layout.ts`), not in Rust.
- **ADR-016:** Modules, Network, and Services are hub nodes with bounded previews; full lists live in the side panel.
- **ADR-017:** Strict CSP (`connect-src ipc: http://ipc.localhost`), ordered `Channel` for tick diffs, `withGlobalTauri: false`, custom-command allow-list via `tauri_build::AppManifest`.
- **ADR-018:** `class60` command line retrieval is isolated, feature-gated, and best-effort on demand (never in ticks).
- **ADR-019:** Authenticode checks are offline, cache-only, and embedded-only (`WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`); always close state with `WTD_STATEACTION_CLOSE`.
- **ADR-020:** Live parent links are labeled **"Reported by Windows"** — never claim "confirmed creator".
- **ADR-021:** Tier 1 Explorer columns are Name, PID, PPID, CPU %, Memory (private working set), and Start time.

---

## Development Setup

### Prerequisites
- **Full Windows build:** Windows 10 22H2 or Windows 11 (x64), Rust stable (MSVC toolchain with `rustfmt` and `clippy`), Visual Studio Build Tools (C++ workload), Node.js 22+, WebView2 runtime.
- **Cross-platform (`processlens-core` + `ui`):** Rust stable (`rustfmt`, `clippy`) and Node.js 22+.

### Verification Commands (Match CI)

Run the same checks enforced by `.github/workflows/ci.yml` before opening a PR.

#### Cross-platform (`core` + `ui`)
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

#### Windows (PowerShell)
```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

Set-Location ui
npm ci
npm run check
npm test
npm run build
Set-Location ..

Set-Location crates/app
..\..\ui\node_modules\.bin\tauri.cmd build --no-bundle
Set-Location ..\..
```

---

## Pull Request Checklist

1. **Scope:** Keep PRs focused and small. Do not mix refactors with behavior changes.
2. **Warnings-free:** `cargo fmt --check`, `cargo clippy ... -- -D warnings`, `npm run check`, and tests must pass with zero warnings.
3. **Tests:** Add unit/fixture tests in `processlens-core` for domain/relationship changes and Vitest tests in `ui/` for layout changes.
4. **No mock data in production:** Keep fixtures strictly inside test modules.
5. **Security & privacy check** (from [SECURITY_REVIEW.md](docs/phase0.1/SECURITY_REVIEW.md) §5):
   - Does the change read any new data category or persist anything to disk?
   - Does it change Windows API flags that could trigger network retrieval (e.g., trust providers)?
   - Does it add or alter process handle access masks? (Must obey the handle-rights contract in [SECURITY.md](SECURITY.md).)
   - Does it add an IPC command or accept new input from the frontend? (Update `AppManifest` allow-list and never accept arbitrary file paths.)
   - Does it introduce any rendering sink for untrusted OS-derived strings?
   - Does it leave any background threads or work running after window close?
6. **Docs:** Update relevant documentation if behavior, IPC DTOs, or keyboard shortcuts change.

---

## Reporting Bugs & Suggesting Features

- For **security issues**, follow [SECURITY.md](SECURITY.md) — do **not** open a public issue.
- For **bugs**, include your ProcessLens version, Windows build (`winver`), standard vs. elevated user context, steps to reproduce, and screenshots/logs with any sensitive command lines or paths redacted.
- For **large features or architectural changes**, open an issue first to discuss alignment with the roadmap and ADRs.

---

## License for Contributions

ProcessLens is dual-licensed under **MIT OR Apache-2.0**. By submitting a pull request, you agree that your contributions will be licensed under both [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE), without additional terms or conditions.
