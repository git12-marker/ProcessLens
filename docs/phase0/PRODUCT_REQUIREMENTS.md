# ProcessLens — Product Requirements

> **Status:** Phase 0 draft. Requirement IDs are stable and are referenced by `ARCHITECTURE.md`, `ROADMAP.md`, and `TESTING_STRATEGY.md`.
> **Priority key:** **M** = MVP (v0.1) must have · **S** = should have (v0.1 if time allows) · **L** = later release · **N** = explicit non-goal.

## 1. Definitions

- **Process key** — the pair (PID, creation time). It identifies one process instance, even if the PID is later reused by another process.
- **Field** — a piece of data that is `Available(value)`, `Unavailable(reason)`, but never a silent default.
- **Confidence** — `Confirmed`, `Inferred(reason)`, or `Unavailable(reason)`. Used on relationships and on individual facts.
- **Snapshot** — one complete sampling pass of the process table. Live data is a sequence of snapshots, not a stream of guesses.
- **Roadmap** — the interactive relationship map for one focus process.

## 2. Functional requirements

### 2.1 Process Explorer

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| FR-101 | Show a live table of all processes the current user can enumerate. | M | Each row shows name, PID, PPID, CPU %, memory, status, start time, publisher (if known), executable path (if available). Rows update at the configured interval (default 1 s). |
| FR-102 | Search processes by name, PID, executable path, and command line (when available). | M | Results filter as the user types within 100 ms for 1,000 processes. Case-insensitive; matches inside the string. |
| FR-103 | Filter processes by simple rules. | M | At least: publisher known/unknown, signed/unsigned, has network endpoints, is a service, user. Filters compose with search. |
| FR-104 | Sort the table by any visible column. | M | Click header toggles ascending/descending. Default sort: CPU descending, then memory descending. Sort stays stable while live updates arrive. |
| FR-105 | Show a collapsible process hierarchy. | M | Tree groups children under their confirmed parent. Processes whose parent is missing or ambiguous appear in a separate group labeled "Parent exited or unknown". |
| FR-106 | Pause and resume monitoring; change refresh interval. | M | Interval options: 0.5 s, 1 s, 2 s, 5 s, manual. Paused state is clearly visible. No sampling runs while paused beyond the last snapshot. |
| FR-107 | Select a process and show a details panel. | M | Details: identity, image, user, start time, parent, command line, CPU and memory history since selection (in memory only), publisher/signature state, enriched relationships. |
| FR-108 | Preserve selection across snapshot updates using the process key. | M | If the process exits, the selection becomes a pinned snapshot marked "Exited at hh:mm:ss"; no live values continue to update. |
| FR-109 | CPU percent is relative to total logical capacity. | M | Formula: `100 × ΔCPU_time / (Δwall × logical_CPU_count)`. Tooltip explains this. Values can be compared with the total shown in the status bar. |
| FR-110 | Highlight processes that exit or start between snapshots. | S | Brief visual marker and optional entry in an "events since pause" list (in memory). |
| FR-111 | Export the current process table or selection to JSON/CSV. | S | User-initiated "Save as…" dialog only. Export includes confidence and availability fields. No automatic export. |
| FR-112 | Command palette (Ctrl+K). | S | Jump to process, switch view, change theme, change refresh rate. |

### 2.2 Process Roadmap (summary — details in `PROCESS_ROADMAP_SPEC.md`)

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| FR-201 | Open the Roadmap for the selected process by double-click, Enter, or "Open roadmap". | M | The focus process is centered and clearly marked. |
| FR-202 | Show the origin chain and launch facts. | M | Parent (confirmed or inferred), ancestor chain up to N levels (default 5, expandable), executable path, command line if available, user, start time, integrity/session if available. |
| FR-203 | Show children and let the user refocus on them. | M | Children are grouped and connected to the focus. Click a child → "Recenter" makes it the focus. |
| FR-204 | Show loaded modules (DLLs) as a grouped band. | M | List is searchable, shows path and, when available, file version/company. Large lists are grouped and truncated with "show all". |
| FR-205 | Show network endpoints owned by the process. | M | Protocol, local address:port, remote address:port, state. Show "none observed" separately from "unavailable". |
| FR-206 | Show Windows services hosted in the process. | M | Service name, display name, state. "No service" vs "unavailable" are distinct. |
| FR-207 | Show publisher/signature information for the executable. | M | Show signer name and signature status when the file is signed; show "unsigned" or "verification failed" or "unavailable" otherwise. |
| FR-208 | Show file handles and locked-file relationships. | L | Not in MVP: requires admin (undocumented handle table) or targeted lookup. |
| FR-209 | Show live/historical activity markers on the map. | L | ETW-based, opt-in elevated mode. |
| FR-210 | Every node and edge has a confidence state and an explanation. | M | UI offers "Why is this here?" for every relationship; explanation is one sentence plus the data source. |
| FR-211 | Clearly separate "none observed" from "cannot see". | M | Empty groups show "None observed (checked at hh:mm:ss)" or "Unavailable: <reason>". Never a blank pane. |
| FR-212 | Roadmap works on a pinned (exited) process. | M | Shows last known relationships, marked "Historical — last seen hh:mm:ss". No live updates for exited nodes. |
| FR-213 | Expand/collapse groups and nodes. | M | Collapsing changes visibility only; data is kept. |
| FR-214 | Legend is always visible. | M | Explains solid/dashed/dotted edges and status icons with text, not color only. |
| FR-215 | Keyboard navigation on the map. | M | Tab/arrow moves focus between nodes, Enter recenters/opens details, Esc returns. Companion list view mirrors the map. |

### 2.3 Process actions (separated from inspection)

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| FR-301 | No state-changing operation in the MVP. | M | v0.1 opens process handles with query rights only (see `SECURITY_AND_PRIVACY.md` §4). No terminate, suspend, priority, or affinity controls. |
| FR-302 | Later: explicit, confirmation-gated actions in a separate module. | L | Off by default in settings; clear warning; never shown in the Roadmap by default; source module isolated from the read-only core. |
| FR-303 | Later: opt-in elevated mode. | L | Separate, user-initiated restart as administrator. The UI always shows an elevation badge. No silent privilege requests. |

### 2.4 Settings and persistence

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| FR-401 | Theme: dark, light, system. | M | Stored locally; default follows Windows. |
| FR-402 | Refresh interval and default Roadmap depth. | M | Stored locally. |
| FR-403 | Settings are stored in a local config file only. | M | No cloud sync, no account. |
| FR-404 | "Clear local data" action. | S | Removes settings and caches; asks for confirmation. |
| FR-405 | Configuration export/import for support cases. | L | Never automatic; contains no process data unless the user also exports it. |

### 2.5 Help and explanations

| ID | Requirement | Priority | Acceptance criteria |
|---|---|---|---|
| FR-501 | Short glossary for system terms. | M | PID, PPID, DLL, module, handle, service, working set, commit, ETW, signed/unsigned, protected process, parent PID reuse. Reachable by `?` or inline help icons. |
| FR-502 | Explain each "unavailable" reason in plain words. | M | Access denied, protected process, process exited, requires administrator, not collected (monitoring not enabled), not supported on this Windows version. |
| FR-503 | Field-level documentation of CPU and memory metrics. | M | Tooltips state what is measured and what it excludes (for example, private working set vs commit). |

## 3. Data availability requirements

ProcessLens must model availability, not assume it. Minimum states per data group:

| Data group | Source (MVP) | Typical non-admin availability | Required UI state when missing |
|---|---|---|---|
| Process list, PID, PPID, name | Tool Help / `sysinfo` | Available for all | n/a |
| Start time, CPU time, memory | `sysinfo` → `GetProcessTimes`, `GetProcessMemoryInfo` | Available for most; can fail on protected/system processes | Unavailable + reason |
| Executable path | `QueryFullProcessImageNameW` | Available with limited query right for most | Unavailable + reason |
| Command line | Native class 60 (undocumented) with fallback | Available for same-user processes; often denied for elevated/other-user | Unavailable + reason |
| Parent chain | PPID + creation-time check | Available, but can be inferred only (PID reuse) | Inferred with cause |
| Loaded modules | `EnumProcessModulesEx` | Same-user and lower integrity; denied for protected/higher-integrity | Unavailable + reason |
| Network endpoints | `GetExtendedTcpTable` / `GetExtendedUdpTable` | Available for system-wide table; filtered by PID | Unavailable + reason (or "none observed") |
| Services | SCM enumeration (`SERVICE_STATUS_PROCESS.dwProcessId`) | Available | Unavailable + reason |
| Publisher / signature | `WinVerifyTrust` + version resource | Available for readable files; cache by path + mtime + size | Unavailable + reason |
| File handles | Not in MVP | Usually requires admin | "Not collected in this version" with explanation |

## 4. Non-functional requirements

### 4.1 Performance and resource use

| ID | Requirement | Target |
|---|---|---|
| NFR-101 | CPU use while idle on Explorer at 1 Hz | Average ≤ 1% of one logical core; peak ≤ 3% during a refresh |
| NFR-102 | Memory use (app + WebView2) with 500 processes | ≤ 200 MB typical; ≤ 300 MB with the Roadmap open |
| NFR-103 | Cold start to interactive Explorer | ≤ 2 s on a typical SSD machine |
| NFR-104 | Process table update latency | ≤ 50 ms Rust sampling for 500 processes (median); UI paint ≤ 1 frame for visible rows |
| NFR-105 | Roadmap open time | ≤ 300 ms for typical processes (≤ 50 modules); ≤ 1 s for 500 nodes |
| NFR-106 | Expensive enrichment (modules, publisher) | Lazy on selection; cached. Publisher check never repeats on every tick. |
| NFR-107 | No busy loops, no polling faster than 0.5 s. | Verified by CPU measurement in tests |

### 4.2 Privacy and security

| ID | Requirement |
|---|---|
| NFR-201 | No telemetry of any kind. No analytics, crash upload, or "usage statistics". |
| NFR-202 | No account, no sign-in, no cloud. |
| NFR-203 | No network connection in the app by default. The production build must not contain an HTTP client capability. Auto-update, if added later, is user-approved and explicitly documented. |
| NFR-204 | Read-only. Query access rights only. No `PROCESS_TERMINATE`, no `PROCESS_VM_WRITE`, no `SeDebugPrivilege` request in the MVP. |
| NFR-205 | Non-admin by default. The app works with the user's normal token. |
| NFR-206 | Process data stays in memory unless the user explicitly exports or saves a snapshot locally. |
| NFR-207 | Local logs contain no command lines, paths, or user names by default. |
| NFR-208 | The Rust backend owns all OS access. The frontend gets only data through a minimal, allow-listed IPC surface. |
| NFR-209 | Untrusted strings (process names, command lines, DLL names, file metadata) are treated as data, never as markup. |
| NFR-210 | Dependencies must be license-compatible and reviewed; the dependency list is kept small. |

### 4.3 Usability and accessibility

| ID | Requirement |
|---|---|
| NFR-301 | A new user can find the top CPU process and open its Roadmap in ≤ 3 actions. |
| NFR-302 | Every visual state has a non-color encoding (label, icon, line pattern, or text). |
| NFR-303 | Full keyboard operation for Explorer, Roadmap, and details. Visible focus. |
| NFR-304 | Contrast meets WCAG 2.1 AA in both themes. |
| NFR-305 | UI text uses plain language; technical terms are defined in the glossary. |
| NFR-306 | The Roadmap has a companion accessible list view with the same relationships. |
| NFR-307 | Text can scale; layout must work from 1024×720 to 4K at 125–200% scaling. |

### 4.4 Reliability

| ID | Requirement |
|---|---|
| NFR-401 | A single process that denies access must never break a refresh. All per-process failures are captured as `Unavailable`. |
| NFR-402 | A process exiting at any moment must be handled without panic or stale "live" data. |
| NFR-403 | The app must work offline; no feature depends on internet access. |
| NFR-404 | Sampling runs in the backend even if the window is hidden or minimized, but only while monitoring is enabled. Closing the app stops all monitoring. |
| NFR-405 | No background service, no driver, no scheduled task, no startup item in the MVP. |

### 4.5 Maintainability and extensibility

| ID | Requirement |
|---|---|
| NFR-501 | OS-specific code is behind one trait so a Linux backend can be added later. |
| NFR-502 | Core logic (identity, confidence rules, tree building, roadmap layout model) is OS-independent and unit-testable without Windows. |
| NFR-503 | Public APIs in core crates are documented. |
| NFR-504 | Build and test must be reproducible with pinned dependencies (`Cargo.lock`, lockfile for frontend). |

## 5. Out of scope (explicit non-goals)

| ID | Non-goal |
|---|---|
| NG-01 | Remote or fleet monitoring. |
| NG-02 | Cloud sync, accounts, or sharing service. |
| NG-03 | Kernel driver or driver-based capture. |
| NG-04 | Memory reading/editing, debugging, code injection. |
| NG-05 | Antivirus verdicts or reputation services. |
| NG-06 | Replacing Task Manager or a resource optimizer. |
| NG-07 | Tracking user behavior or persisting history without explicit action (session recording is a later opt-in feature). |

## 6. Requirement traceability

Roadmap phases in `ROADMAP.md` map to these IDs:

- **Phase 1 (Foundation):** FR-101 to FR-110, FR-401, FR-402, FR-501, FR-503, NFR-101 to NFR-107, NFR-201 to NFR-210.
- **Phase 2 (Roadmap MVP):** FR-112 (optional), FR-201 to FR-207, FR-210 to FR-215, FR-502, FR-301.
- **Phase 3 (Extended trust and visibility):** FR-208, FR-209, FR-303, FR-110, FR-111.
- **Phase 4 (Actions and history):** FR-302, FR-405, session history.
- **Phase 5:** Linux backend.
