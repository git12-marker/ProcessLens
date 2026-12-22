# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `0.1.x` | Yes |
| `< 0.1.0` | No (pre-implementation planning/spike artifacts) |

---

## Privacy & Offline Guarantee

> **ProcessLens makes no network requests; signature checks use cached certificates only; no telemetry.**

ProcessLens does not include an HTTP client crate, telemetry SDK, account system, cloud backend, or auto-updater. All process inspection happens locally in memory and stops when the window closes.

**Residual OS/runtime behavior:** Windows itself and the system Microsoft Edge WebView2 runtime may perform background OS-level operations (such as root certificate auto-updates or runtime update checks) outside ProcessLens's control. ProcessLens code itself does not initiate outbound network traffic.

---

## Security Architecture & Binding Controls

Detailed review history and binding security requirements (`SPR-01` through `SPR-14`) are documented in [docs/phase0.1/SECURITY_REVIEW.md](docs/phase0.1/SECURITY_REVIEW.md).

### 1. Strict Handle-Rights Contract

ProcessLens is read-only and non-admin by default. It never retries a denied handle request with wider rights or an elevation prompt.

| Operation | Access Mask | Lifetime |
|---|---|---|
| Baseline ticks (times, memory, image path) | `PROCESS_QUERY_LIMITED_INFORMATION` | Opened per PID, closed immediately |
| Token / user / elevation & isolated `class60` command line | `PROCESS_QUERY_LIMITED_INFORMATION` | On demand for selected process only, closed immediately |
| Loaded module enumeration | `PROCESS_QUERY_INFORMATION \| PROCESS_VM_READ` | On demand for selected process only, closed immediately |
| Signature verification | No process handle | File read by `WinVerifyTrust` using the backend-resolved path |

**Never requested:**
- `PROCESS_TERMINATE`
- `PROCESS_VM_WRITE`
- `PROCESS_VM_OPERATION`
- `PROCESS_CREATE_THREAD`
- `PROCESS_CREATE_PROCESS`
- `PROCESS_DUP_HANDLE`
- `PROCESS_SET_INFORMATION`
- `PROCESS_SUSPEND_RESUME`
- `PROCESS_SET_QUOTA`
- `SeDebugPrivilege` or token modification

### 2. Hardened Tauri 2 Shell & CSP

- **Content Security Policy (production):**
  ```text
  default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost; img-src 'self' data:; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'
  ```
  - No `'unsafe-eval'`, no remote origins, and `dangerousDisableAssetCspModification` is not set.
  - `connect-src ipc: http://ipc.localhost` is required solely for Tauri 2's local IPC transport on Windows.
  - `style-src 'self' 'unsafe-inline'` supports runtime styling used by Svelte and Cytoscape.js; scripts remain strictly `'self'`.
- **`withGlobalTauri: false`** — the UI imports typed APIs from `@tauri-apps/api`.
- **Zero Tauri plugins** — no shell, filesystem, HTTP, or updater plugins are compiled in.
- **Custom-command allow-list** — IPC commands are restricted via `tauri_build::AppManifest` and minimal capability files.
- **No arbitrary path inputs from the frontend** — `verify_signature(key)` accepts only a `ProcessKey`; the executable path is resolved inside Rust from the tracked process table.
- **Ordered tick stream** — live updates flow over a single typed `tauri::ipc::Channel`.
- **Text-only rendering** — OS-derived strings (names, paths, command lines, signer names) are never inserted as raw HTML.

### 3. Offline, Cache-Only, Embedded-Only Authenticode Verification

Signature verification in v0.1.0 ([ADR-019](docs/phase0.1/DECISION_CHANGELOG.md)) calls `WinVerifyTrust` with mandatory offline flags:

- `dwUIChoice = WTD_UI_NONE`
- `fdwRevocationChecks = WTD_REVOKE_NONE`
- `dwProvFlags |= WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`
- `WTD_STATEACTION_CLOSE` is always called on every exit path.
- ProcessLens **never** retries without `WTD_CACHE_ONLY_URL_RETRIEVAL`.
- Catalog signatures are not verified in v0.1.0 (planned for v0.2); files without embedded signatures are labeled *"No embedded signature found (catalog signatures not checked in v0.1)"*.
- File version `CompanyName` is displayed separately as untrusted file metadata.

### 4. Data Handling & Command-Line Sensitivity

- All process data (snapshots, diffs, modules, network endpoints, services, signature cache) lives strictly in bounded in-memory structures and is discarded on exit.
- Only user preferences (theme, refresh interval, depth, privacy toggle) are written to a local JSON settings file.
- No auto-start entries, Windows services, kernel drivers, scheduled tasks, or background helper processes are installed.
- Command lines and paths may contain secrets (tokens, signed URLs, internal hostnames). ProcessLens provides a **Hide sensitive values** toggle in the UI and reminds users that command lines are process-provided data that can be altered by the process itself.

---

## Out-of-Scope Threats

The following are outside ProcessLens v0.1.0's threat boundary:

- A compromised OS kernel or kernel-mode malware.
- A local administrator account (an administrator can already read everything ProcessLens can observe).
- Background network traffic initiated independently by Windows or the WebView2 runtime.
- ProcessLens does not claim to be an antivirus, EDR, or malware-verdict tool.

---

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

1. Use **GitHub Private Vulnerability Reporting** via this repository's **Security → Advisories → Report a vulnerability** page:
   `https://github.com/git12-marker/ProcessLens/security/advisories/new`
2. Include enough information to reproduce and assess the issue:
   - ProcessLens version and Windows build (`winver`)
   - Whether ProcessLens was running as a standard user or administrator
   - Affected crate/component (`processlens-core`, `processlens-windows`, `processlens-app`, or `ui`)
   - Clear reproduction steps or proof of concept
   - Expected vs. actual behavior and potential impact
3. **Response expectations:**
   - Acknowledgement: within **3–5 business days**
   - Initial triage and severity assessment: within **10 business days**
   - Fix coordination: we will keep you updated and coordinate disclosure once a patch is available.
4. We welcome reports covering IPC boundary bypasses, unexpected outbound network requests, handle-rights violations, CSP regressions, HTML/script injection via OS-derived strings, or supply-chain issues in dependencies.
