# ProcessLens — Security and Privacy

> **Status:** Phase 0 draft. These requirements are binding for all phases. Any change needs an ADR in `DECISIONS.md`.

## 1. Privacy principles (product-level commitments)

1. **No telemetry.** No analytics, metrics, counters, crash upload, "anonymous usage", or phone-home checks.
2. **No accounts.** No sign-in, no cloud, no license server.
3. **No network connectivity.** The MVP binary must not open network sockets. No HTTP client is compiled into the app or enabled in the frontend. (An optional auto-update mechanism is a separate, owner-approved future decision — Q4.)
4. **No background collection.** Monitoring runs only while the app window is open and monitoring is not paused. Closing the app stops all sampling. No service, driver, startup entry, or scheduled task.
5. **Local data only.** Process data lives in memory. Persisted: user settings. User-initiated export writes to a user-chosen path.
6. **Read-only by default.** The app opens processes with query rights only.
7. **No unnecessary administrator rights.** The app runs with the normal user token. Elevation, if added later, is an explicit, visible, user-initiated mode.
8. **No hidden behavior.** Everything the app reads and writes is documented in this file and visible in the UI (data sources, refresh interval, logs, exports).

## 2. What data ProcessLens reads

| Category | Examples | Sensitivity | Where it goes |
|---|---|---|---|
| Process metadata | PID, PPID, name, start time, CPU, memory, status | Medium (reveals installed apps and activity) | Memory only; shown in UI; export only by user |
| Image and command line | Executable path, arguments (can contain secrets, URLs, tokens!) | High | Memory only; shown in UI; **excluded from logs by default**; included in export only if the user selects fields |
| User/session | Account name, SID, session ID | Medium | Memory only; UI |
| Modules | DLL paths | Medium | Memory only; UI |
| Network endpoints | Addresses, ports, remote hosts | High (browsing/behavior) | Memory only; UI; not persisted |
| Services | Service names/states | Low–Medium | Memory only; UI |
| Publisher/signature | Signer, cert chain status, file metadata | Low | Memory (cached by file path) |
| Settings | Theme, interval, options | Low | Local config JSON |

Warning to users (in UI and README): command lines and network endpoints can contain sensitive data. Exported files and shared screenshots can reveal account names, paths, and secrets. The export dialog states this.

## 3. Threat model

| # | Threat | Example | Likelihood | Impact | Controls |
|---|---|---|---|---|---|
| T1 | **Data exfiltration by the app** | Compromised or malicious dependency sends process data out | Low (but high trust impact) | High | No HTTP stack; no network capability; Tauri capabilities minimal; lockfile + review of dependencies; reproducible builds later |
| T2 | **Untrusted data rendered as code (injection)** | A process name, command line, DLL path, or signer name contains HTML/JS (`<img onerror=...>`) | Medium | High (if frontend has powerful APIs) | Frontend renders all OS strings as text (no `innerHTML`); strict CSP; no `eval`; backend validates/escapes; capability model limits damage |
| T3 | **Frontend compromise → backend abuse** | XSS in WebView2 calls IPC commands | Medium | Medium–High | Minimal command surface; commands accept only typed keys/options and paths only on user save; no shell/fs/http plugins; capability allow-list includes only our commands; no remote content |
| T4 | **Privilege abuse / elevation** | App requests admin and exposes actions; malicious local user triggers it | Low | High | MVP runs non-admin; never calls `AdjustTokenPrivileges` to enable `SeDebugPrivilege`; query rights only; elevation (later) is user-initiated and read-only until actions are designed separately |
| T5 | **Dangerous actions reachable** | Process termination added to the same module as inspection | Low in MVP (no actions) | High (data loss if later abused) | Actions live in a separate crate/module, disabled by default, behind confirmation; no actions in MVP (FR-301) |
| T6 | **Local attacker / other user on machine** | Another user reads exported file, config, or logs | Medium | Medium | No data persistence by default; user-chosen export location; logs without sensitive values; no world-readable data directory |
| T7 | **Update channel compromise** | Malicious update delivers code | Medium (if updater added) | Critical | MVP: no updater. Later: signed updates (Tauri requires signing), key offline, documented release process (Q4) |
| T8 | **Supply chain** | A crate/npm package gains malicious code, typosquatting | Medium | High | Small dependency list; pin versions and lockfiles; `cargo deny`/`cargo audit` and `npm audit` in CI; review new dependencies; no postinstall scripts in frontend deps |
| T9 | **Log leakage** | Full command lines written to log files | Medium | High | Logs disabled by default; opt-in diagnostic log; redact command lines/paths/users; local only; clear button |
| T10 | **Screenshot/screen-share leakage** | User shares a Roadmap showing tokens in command line | Medium | Medium | UI marks sensitive fields; README privacy note; "Hide command lines" display toggle in settings (default: show, since the tool is for inspection; toggle hides values in UI and exports) |
| T11 | **Denial of service / resource abuse by the app itself** | Sampling every 100 ms, huge module scan on each tick | Low | Medium | Minimum interval 0.5 s; expensive data lazy and cached; budgets in NFR-101 to NFR-107 |
| T12 | **Process race conditions** | PID reused during a query yields data for the wrong process | Medium | Medium (wrong facts) | Process key = PID + creation time; re-check identity after opening; mark stale/inferred; don't mix values across keys |

Out of scope for the MVP threat model: full local-admin compromise (an admin can read everything anyway), physical access, kernel-mode malware, and attacks that require already running code at higher integrity.

## 4. Access rights and privileges

### 4.1 MVP (non-admin, read-only)

| Operation | Access right | Notes |
|---|---|---|
| Enumerate processes | Tool Help / `sysinfo` | No per-process handle needed |
| Path, times, memory | `PROCESS_QUERY_LIMITED_INFORMATION` | Preferred minimal right |
| Command line (class 60) | `PROCESS_QUERY_LIMITED_INFORMATION` | Same-user processes generally work; elevated/protected fail → `Unavailable` |
| Modules | `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` | **Only** when the user opens the Roadmap for that process; read-only; fails cleanly |
| Network / services / signature | System tables / files | No process handle beyond above |

Never requested in MVP: `PROCESS_TERMINATE`, `PROCESS_VM_WRITE`, `PROCESS_VM_OPERATION`, `PROCESS_CREATE_THREAD`, `PROCESS_CREATE_PROCESS`, `PROCESS_DUP_HANDLE`, `PROCESS_SET_INFORMATION`, `PROCESS_SUSPEND_RESUME`, `PROCESS_SET_QUOTA`. Never: `SeDebugPrivilege` enable, driver load, debug privilege, `WriteProcessMemory`, `CreateRemoteThread`.

### 4.2 Later (opt-in elevated mode, v0.2+)

- Separate, explicit user action ("Restart with administrator rights to see more details"). The app shows an "Elevated" badge for the whole session.
- Elevated mode widens read visibility (other users' command lines, more processes' modules). It does **not** auto-enable actions.
- Decisions to record before implementation: single elevated process vs. separate helper process; how to prevent the elevated backend from being driven by arbitrary web content; how the UI signals the boundary.

### 4.3 Dangerous actions (separate feature, not MVP)

- A separate module (and likely a separate command namespace) for `terminate_process`, `suspend`, `set_priority`, etc.
- Off by default in settings; the Explorer and Roadmap show no action buttons unless the user enables the feature.
- Confirmation dialog shows the process name, PID, user, and a warning about unsaved work. Terminating a tree is a separate, clearly named action.
- Tests must verify that no action command is reachable when the feature is disabled.

## 5. Application security requirements

| ID | Requirement | Verification |
|---|---|---|
| SPR-01 | Production build includes no HTTP client capability and no shell/fs plugins in Tauri capabilities. Only commands in `ARCHITECTURE.md` §5. | Capability file review; test build attempts unknown commands → denied; dependency scan |
| SPR-02 | Content Security Policy: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'` (or stricter, hashed styles); no `unsafe-eval`; `connect-src 'none'`; `img-src 'self' data:`; no remote frames/objects. | `tauri.conf.json` review; runtime test with report-only vs enforce |
| SPR-03 | Frontend never uses `innerHTML`/`dangerouslySetInnerHTML`-style sinks for OS-derived strings. Use text nodes/framework escaping. | Lint rule + code review |
| SPR-04 | All IPC inputs are typed and validated (PID range, creation time, max string lengths, option enums). Unknown keys or paths are rejected. | Unit tests in app crate |
| SPR-05 | Process data is never written to temporary files or crash reports. | Code review; no crash reporter dependency |
| SPR-06 | Logging is off by default. Opt-in logs redact command lines, user names, and paths, or omit them. | Review + test |
| SPR-07 | No auto-start, no service, no scheduled task, no background thread after window close. | Manual verification; process monitor check |
| SPR-08 | Exports require a user-chosen path via the system dialog; no fixed default path in user folders. | Manual test |
| SPR-09 | Release artifacts are built reproducibly from tagged source and ideally code-signed by the publisher (cert cost is an owner decision). | Release checklist |
| SPR-10 | Update mechanism (if added) uses signed updates and clear user consent; absent from MVP. | Decision Q4 |
| SPR-11 | Dependency policy: permissive licenses compatible with the project license; no packages with known critical advisories; lockfiles committed. | `cargo deny`, `cargo audit`, `npm audit`. |

## 6. Data flow diagram (MVP)

```mermaid
flowchart LR
    OS["Windows APIs<br/>(read-only query rights)"] -->|"process data"| BE["Rust backend<br/>in memory"]
    BE -->|"typed IPC on local window"| UI["WebView2 UI<br/>text-only rendering, strict CSP"]
    UI -->|"user export"| FILE["User-chosen local file"]
    BE -->|"settings only"| CFG["Local config JSON"]
    BE x--x NET(("Network")):::off
    BE x--x TEL(("Telemetry")):::off
    classDef off stroke-dasharray: 4 4,color:#888
```

## 7. Privacy review checklist for new features

Before any feature is added after Phase 0, answer these questions in the PR/ADR:

1. Does it read new data categories? Add them to §2.
2. Does it persist data? Where, for how long, how does the user clear it?
3. Does it open a network connection? (Default answer must be no; needs owner approval.)
4. Does it request new access rights or elevation?
5. Does it add a new IPC command or frontend dependency? Update capabilities and review.
6. Does it add untrusted strings to a new rendering sink?
7. Does it change background behavior when the window is closed?
8. Update the threat model if a new threat appears.

## 8. Incident and disclosure

- `SECURITY.md` in the repo at Phase 1 (draft: report vulnerabilities privately via GitHub Security Advisories; do not open public issues for exploitable problems; no bug bounty).
- Release notes must list capability or permission changes.

## 9. Open security decisions (owner)

| ID | Question | Recommendation |
|---|---|---|
| Q3 | Is process termination in scope at all? | Keep it out of v0.1; decide before v0.2 |
| Q4 | Auto-update or manual downloads? | Manual downloads for v0.1; no updater |
| Q5 | Code-signing certificate for releases? | Plan for it before public release; budget decision |
| Q6 | Elevation design for v0.2 (ETW / wider visibility) | Single opt-in elevated relaunch; read-only; no actions in the same release |
| Q10 | Default display of command lines | Show in UI with a "Hide sensitive values" toggle; never in logs |
