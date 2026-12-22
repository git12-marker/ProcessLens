# ProcessLens — Technical Research

> **Status:** Phase 0 research, December 2026. Facts below come from the sources listed in §8. Version numbers move; pin exact versions at the start of Phase 1.

## 1. Existing solutions

| Tool | Platform / license | Strong points | Limits for our use case |
|---|---|---|---|
| **Windows Task Manager** | Windows, proprietary, built in | Fast overview of resource use; grouped apps; startup impact | No relationship map; no modules/handles/network per process; limited detail. |
| **Sysinternals Process Explorer** | Windows, free, **not open source** | Excellent process tree; handles and DLL panes; signature checking; powerful search | Information is split across tree and lower panes; tree answers only "what started what"; not open source; UI is dated. |
| **Sysinternals Process Monitor (Procmon)** | Windows, free, **not open source** | Deep real-time file, registry, process, and network event capture with filters | Event trace tool, not a relationship browser; heavy; needs capture setup; not a map. |
| **System Informer** (formerly Process Hacker) | Windows 10/11, **MIT**, open source | Very strong: process tree, handles/DLLs search, network, services, threads, GPU, disk, built-in event monitor, portable | Dense advanced UI aimed at power users; separate tabs/views, not one unified evidence-labeled relationship map; uses native code and some admin features. |
| **Process Lasso** | Windows, proprietary (free + Pro) | Automation (priorities, affinity), tree view, rules | Optimizer, not an investigator's relationship explorer. |
| **WPR / WPA** | Windows, proprietary (ADK) | Deep ETW recording and analysis | Steep learning curve; trace tool, not live process browser. |
| **NirSoft utilities** | Windows, freeware, mostly not open source | Small focused tools (CurrProcess, ProcessThreadsView, LoadedDllsView) | Separate table tools, not one interactive map. |
| **btop / htop** | Linux/Unix, Apache-2.0 / GPL-2.0 | Fast, attractive terminal monitors | Resource monitoring; no cross-relationship map. |
| **GNOME System Monitor / Mission Center / KDE System Monitor** | Linux, GPL family | Good modern monitors, tree views, GPU and network views | Resource dashboards; Mission Center notes per-process network monitoring needs manual setup; not relationship maps. |
| **EDR process-tree visualizers** (e.g., EDR-Process-Explorer, EDR_Process_Grapher, msticpy ProcessTree) | Open source, event-data tools | Graph/tree of ancestry from event logs | Offline analysis of security events, not a live local Windows inspector with modules/network. |

Sysinternals licensing: Microsoft states that Sysinternals source code is no longer offered for download or license. It is free to use, not open source.

### 1.1 What is missing (the gap)

- Process Explorer and System Informer show a tree and separate detail views. Neither documents a single interactive map that joins **parentage, modules, services, and network endpoints** around a selected process with explicit confidence and provenance labels.
- None of these tools make "inferred" and "unavailable" first-class, consistent states with an explanation in the main view.
- None offer a focused "map" interaction model (origin on one side, children and resources on the other, recenter on any node).

ProcessLens should therefore avoid duplicating: full resource-monitoring dashboards, process control suites, debugging, driver management, malware reputation, and event-capture tools. It should specialize in one thing: an honest, interactive, egocentric relationship map.

## 2. Windows process inspection APIs

Legend: **D** = documented on Microsoft Learn · **N** = native/undocumented or not a published contract (higher compatibility risk) · Access rights assume a normal, non-admin user token.

| Capability | API | Docs | Access / notes | MVP use |
|---|---|---|---|---|
| List processes + PPID | `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)`, `Process32First/Next` | D | Read-only snapshot; gives PID, PPID, exe name, thread count, base priority. No start time or CPU times. | Fallback / baseline |
| Full process list in one call | `NtQuerySystemInformation(SystemProcessInformation)` | D but warns API may change; structure has reserved fields | One cheap call returns PID, PPID, threads, handles, session, create/CPU times, memory stats. Windows 11 26100.4770+ adds `SystemBasicProcessInformation` with a `SequenceNumber` to detect PID reuse. | Optional optimization; isolate behind adapter |
| Process list (Rust crate) | `sysinfo` 0.40.x (MIT) | D | Cross-platform. Gives processes, CPU %, memory (RSS on Windows), exe, cmd, start time, parent, status, user. `cmd()` docs warn admin may be needed for some processes. | **Primary baseline** |
| Per-process detailed list | `WTSEnumerateProcessesEx` (`WTS_PROCESS_INFO_EX`) | D | PID, name, session, threads, handles, pagefile, working set, user/kernel time, SID. No PPID, no create time. | Not needed |
| WMI `Win32_Process` | WMI | D | Rich fields (PPID, command line, IO counters, create time) | Too heavy for live polling; avoid |
| CPU time | `GetProcessTimes` | D | `PROCESS_QUERY_LIMITED_INFORMATION` or `PROCESS_QUERY_INFORMATION`. Cumulative kernel + user 100 ns ticks. | Yes |
| CPU percent | Compute from deltas | D | `100 × ΔCPU / (Δwall × logical CPUs)`. Task Manager (since Win 8) uses Processor Utility counters for total CPU; per-process exact algorithm is not formally published. Do not promise identical numbers. | Yes |
| Memory | `GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX2`) | D | `PROCESS_QUERY_LIMITED_INFORMATION`; gives working set, private working set, private commit (`PrivateUsage`). | Yes |
| Image path | `QueryFullProcessImageNameW` | D | `PROCESS_QUERY_LIMITED_INFORMATION`. | Yes |
| Command line | `NtQueryInformationProcess` class 60 (`ProcessCommandLineInformation`) | **N** (documented only by community; MS Learn does not list class 60) | Works since Windows 8.1 with `PROCESS_QUERY_LIMITED_INFORMATION` for same-user processes; fails for higher-integrity/protected processes. Used by psutil and System Informer. PEB reading is the older, heavier alternative (`PROCESS_VM_READ`). | Yes, isolated adapter; Unavailable on failure |
| Parent identity / PID reuse | PPID + creation time comparison; ETW ProcessStart records parent at event time | D (WMI remarks warn about PID reuse) | If parent PID does not exist, or its creation time is later than the child's, the parent link is **inferred/unknown**, not confirmed. No general documented API proves a live parent-child relation after the fact. | Yes — core of confidence model |
| Loaded modules | `EnumProcessModulesEx(LIST_MODULES_ALL)` + `GetModuleFileNameExW` / `GetModuleBaseNameW` | D | Typical example uses `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`. A 64-bit app can list 32- and 64-bit modules; a 32-bit app cannot. Denied for protected/higher-integrity processes. | Yes (64-bit build only) |
| Publisher / signature | `WinVerifyTrust` (Authenticode), signer info; `GetFileVersionInfo`/`VerQueryValue` for `CompanyName` | D; `CryptQueryObject` deprecated | `CompanyName` is file metadata, not proof of identity. Cache results by path + size + mtime. | Yes |
| Network endpoints by PID | `GetExtendedTcpTable`, `GetExtendedUdpTable` (`TCP_TABLE_OWNER_PID_*`, `UDP_TABLE_OWNER_PID`) | D | System-wide tables filtered by PID; IPv4 and IPv6; no documented blanket admin requirement. | Yes |
| Services by PID | `EnumServicesStatusEx(SC_ENUM_PROCESS_INFO)`, `SERVICE_STATUS_PROCESS.dwProcessId` | D | Shared-process services map several services to one PID. | Yes |
| File handles by process | `NtQuerySystemInformation(SystemExtendedHandleInformation)` | **N** | System-wide handle enumeration; Sysinternals Handle requires admin. Undocumented layout; isolate. | **No (post-MVP)** |
| "Which process locks this file?" | Restart Manager: `RmRegisterResources` + `RmGetList` | D | Targeted question only; returns applications/services using a registered resource. | Post-MVP |
| Process start/stop/image events | ETW provider `Microsoft-Windows-Kernel-Process`, GUID `{22FB2CD6-0E7B-422B-A0C7-2FAD1FD0E716}`; tasks: 1 ProcessStart, 2 ProcessStop, 5 ImageLoad, 6 ImageUnload | D (provider); event IDs from manifest | Real-time session control needs admin or membership in Performance Log Users. Requires a running capture; no retrospective history. | **No (post-MVP, opt-in elevated)** |
| Terminate process | `TerminateProcess` with `PROCESS_TERMINATE` | D | State-changing; not inspection. | **No (explicit later feature)** |
| Job objects | `IsProcessInJob` | D | Job membership can group processes, but is not a general parent-child verification API. | Optional later |

### 2.1 Key conclusions

1. A useful non-admin, read-only tool is possible with documented APIs. Most gaps are **access** limits (protected/elevated/other-user processes), not missing APIs.
2. Parent links can never be fully "confirmed" after the parent exits. The UI must say so.
3. Command-line access via class 60 and system-wide handle enumeration are the only places that depend on undocumented behavior. Keep both behind one Windows adapter with graceful failure.
4. ETW adds real event evidence but needs elevation. Keep it out of the MVP and make it opt-in later.
5. Build the app as 64-bit only so module enumeration sees both 32- and 64-bit modules.

## 3. Desktop UI stacks (Rust-focused)

| Stack | Late-2026 status / license | Windows runtime | Fit for live table + node map | Notes |
|---|---|---|---|---|
| **Tauri 2** (selected) | 2.13.1 (Dec 2026), stable; MIT OR Apache-2.0 | System WebView2 | Good; Rust backend owns data, web UI for table and graph | Small app footprint (shared WebView2, not bundled); WebView2 preinstalled on Win 11 and on Win 10 1803+ in practice; installer can handle it. Strong capability/ACL security model. IPC is JSON-like — use compact diffs and pull-based reads. |
| egui / eframe | 0.38.x; MIT OR Apache-2.0 | Native GPU | Very good for custom drawing, all-Rust | Good alternative; graph widget ecosystem is younger (egui_graphs); accessibility less mature (AccessKit present, but custom-drawn content needs work). |
| iced | 0.14; MIT | Native | Good; table widget available | Still 0.x; accessibility is a known weak area. |
| Slint | 1.19.x; GPLv3 / royalty-free / commercial | Native | Good lists | License review required for a permissive open-source app; table accessibility gap issue open. |
| Dioxus | 0.7 stable; MIT/Apache | WebView | Similar class to Tauri | Desktop uses webview; would duplicate Tauri's role. |
| GPUI | 0.3, pre-1.0; Apache-2.0 | Native GPU | Promising | API stability risk. |
| Flutter | 3.50 stable; BSD-3 | Bundled engine (Dart) | Good | Adds a second language (Dart) next to Rust. |
| Electron | 45.x; MIT | Bundled Chromium (~100 MB+) | Good | Heavy; Rust would be a sidecar. |

**Why Tauri 2:** Rust is the backend language we want; the web frontend gives access to mature graph libraries and strong table rendering with virtualization; app footprint is low; license is permissive; the security model (capabilities) fits a minimal IPC surface. Costs: WebView2 process memory, IPC serialization, and a two-language codebase. Mitigations: keep sampling/filtering/layout data in Rust, send compact updates, strict CSP, no remote content.

## 4. Graph visualization libraries

| Library | License | Render | Scale | Layouts | Notes |
|---|---|---|---|---|---|
| **Cytoscape.js** (selected) | MIT | Canvas (WebGL experimental) | ~1–2k nodes reasonable; edges and complex styles cost more | Built-in + Dagre/ELK extensions; accepts explicit coordinates | First-party TS types since 3.31; ~136 KB min+gzip (third-party estimate); strong styling and graph API. |
| XYFlow — React Flow / Svelte Flow | MIT | DOM nodes + SVG edges | Good to a few hundred; dense 2k DOM nodes cost more | External (Dagre/ELK/D3) | Excellent custom node UI and documented keyboard/a11y; good fallback if roadmap needs rich node cards. |
| sigma.js | MIT | WebGL 2 | Very large graphs | Renderer only (graphology layouts) | Great rendering; more custom work for layered roadmap. |
| vis-network | Apache-2.0 | Canvas | "few thousand" per project docs | Hierarchical, physics | Quick prototype; less precise custom semantics. |
| D3 (force/hierarchy) | ISC | SVG/Canvas (you build it) | Depends on your code | Force, tree, cluster | Maximum control, maximum effort. |
| reagraph | Apache-2.0 | WebGL (React/Three) | Large networks | Force, tree, radial, hierarchical | React-only; three.js dependency stack. |
| egui_graphs | MIT | egui painter | Unverified at 2k | Force, hierarchical, custom | Native-only alternative; accessibility and 2k benchmarks unproven. |
| petgraph (Rust) | MIT/Apache-2.0 | none (data structure) | n/a | n/a | Use in Rust core for graph logic, not rendering. |

**Decision:** Cytoscape.js for the map. The layered roadmap layout is computed by our own code (deterministic, stable on updates); a force simulation is not used because it hides meaning and moves nodes unexpectedly. Fallback: XYFlow with Svelte Flow if custom node cards or built-in keyboard/a11y become more important than dense-graph performance.

No primary-source benchmark exists for exactly our workload. Phase 2 must include a small prototype benchmark (500 nodes, 1,000 edges) with the real stack.

## 5. Rust crates and other dependencies (proposed)

| Purpose | Candidate | License | Notes |
|---|---|---|---|
| Windows bindings | `windows` crate (microsoft/windows-rs) | MIT OR Apache-2.0 | Official Microsoft crate; typed bindings for Win32 APIs used above. |
| Baseline process/system info | `sysinfo` 0.40.x | MIT | Active, cross-platform (Linux path later); also covers CPU count, memory, users. |
| Serialization | `serde`, `serde_json` | MIT OR Apache-2.0 | IPC and export. |
| Tauri bridge | `tauri` 2.13.x | MIT OR Apache-2.0 | Commands and capability config. |
| Time | `time` or `chrono` | MIT/Apache-2.0 | Local time display of start times. |
| Graph logic (optional) | `petgraph` | MIT OR Apache-2.0 | Cycle-safe graph building in core; may use plain maps for simplicity. |
| Error handling | `thiserror`, `anyhow` | MIT/Apache-2.0 | Library vs app errors. |
| Frontend | Svelte 5 + TypeScript + Vite | MIT | Small bundle, good fit with Cytoscape (framework-agnostic). |
| Graph view | `cytoscape` 3.35.x | MIT | See §4. |
| Tests | built-in `cargo test`; `insta` (snapshot tests optional) | Apache-2.0 | Snapshot fixtures for roadmap models. |

Not planned: HTTP client, analytics, database, shell plugin, filesystem-write plugin in the frontend. `tokio` comes with Tauri; a dedicated sampling thread does not need a separate runtime.

## 6. Name and prior art

The name **ProcessLens** is already in use:

- `Dreamucxe/ProcessLens` (GitHub, MIT, Android, Kotlin/Compose): an Android process observatory with an explicit "never fabricate a reading" model, restricted-data labels, and a parent/child tree. Closest conceptual prior art for honest availability labels, but not a Windows desktop roadmap.
- `ProcessLens/processlens-vscode`: a VS Code productivity extension (unrelated concept).
- A Devpost hackathon project named "ProcessLens".

Consequence: the owner must decide whether to keep the name, check trademarks in their region, and check GitHub/npm/crates availability before Phase 1 creates repositories or packages (`DECISIONS.md` Q1). The honesty/availability idea itself is not novel and should not be marketed as unique; the roadmap experience is the differentiator.

## 7. Risks found in research

| Risk | Impact | Mitigation |
|---|---|---|
| Undocumented command-line class 60 changes | Command line unavailable on a future Windows build | Isolate in `platform` adapter; test on Insiders builds; fall back to "Unavailable"; never crash |
| Undocumented handle table (post-MVP) | Feature instability | Keep out of MVP; consider Restart Manager targeted lookup first |
| PID reuse gives wrong parent | Wrong claims about origin | Process key includes creation time; mark as inferred when parent is missing/later |
| Access denied is common (protected, elevated, other user) | "Half-empty" UI could look broken | Design around availability reasons; tests with real processes; clear explanation of what admin would unlock |
| Tauri/WebView2 IPC with big payloads | UI jank | Compact diffs, pagination of modules, lazy loading, pull-based requests |
| WebView2 memory baseline | Memory budget | Measure in Phase 1; set budgets; virtualize table |
| Accessibility of canvas graph | Excluded users; regressions | Companion DOM list, keyboard control, non-color encodings |
| Name collision | Legal/identity problem, confusion | Owner decision before naming packages/repo |
| Dependency drift (0.x crates) | Breakage | Pin versions; small dependency set; cargo-deny in CI later |
| Testing process behavior needs many real process states | Blind spots | Fixture snapshot model + VM matrix + manual checklist (`TESTING_STRATEGY.md`) |

## 8. Sources

Microsoft Learn:
- Tool Help snapshots: https://learn.microsoft.com/en-us/windows/win32/toolhelp/snapshots-of-the-system
- `NtQuerySystemInformation`: https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntquerysysteminformation
- `NtQueryInformationProcess`: https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryinformationprocess
- Process security and access rights: https://learn.microsoft.com/en-us/windows/win32/procthread/process-security-and-access-rights
- `GetProcessTimes`: https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes
- `GetProcessMemoryInfo` / `PROCESS_MEMORY_COUNTERS_EX2`: https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-getprocessmemoryinfo
- `QueryFullProcessImageNameW`: https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-queryfullprocessimagenamew
- `EnumProcessModulesEx`: https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-enumprocessmodulesex
- `WinVerifyTrust`: https://learn.microsoft.com/en-us/windows/win32/api/wintrust/nf-wintrust-winverifytrust
- `GetExtendedTcpTable`: https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable
- `EnumServicesStatusEx`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-enumservicesstatusexa
- Restart Manager (`RmRegisterResources`, `RmGetList`): https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmregisterresources
- WMI `Win32_Process`: https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process
- ETW system providers (`Microsoft-Windows-Kernel-Process` GUID): https://learn.microsoft.com/en-us/windows/win32/etw/system-providers
- Controlling ETW sessions: https://learn.microsoft.com/en-us/windows/win32/etw/controlling-event-tracing-sessions
- `TerminateProcess`: https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess
- CPU usage over 100% (Task Manager counters): https://learn.microsoft.com/en-us/troubleshoot/windows-client/performance/cpu-usage-exceeds-100
- Sysinternals Process Explorer: https://learn.microsoft.com/en-us/sysinternals/downloads/process-explorer
- Sysinternals license FAQ: https://learn.microsoft.com/en-us/sysinternals/license-faq
- Sysinternals Handle: https://learn.microsoft.com/en-us/sysinternals/downloads/handle

Other:
- Tauri releases (2.13.1, Dec 12 2026): https://tauri.app/release/tauri ; crate: https://crates.io/crates/tauri
- Tauri security model: https://v2.tauri.app/security ; capabilities: https://v2.tauri.app/security/capabilities
- Tauri IPC: https://v2.tauri.app/concept/inter-process-communication
- Tauri Windows installer / WebView2 options: https://v2.tauri.app/distribute/windows-installer
- WebView2 distribution: https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/evergreen-vs-fixed-version
- System Informer (MIT): https://github.com/winsiderss/systeminformer
- Cytoscape.js releases: https://github.com/cytoscape/cytoscape.js/releases ; performance: https://github.com/cytoscape/cytoscape.js/blob/unstable/documentation/md/performance.md
- XYFlow: https://github.com/xyflow/xyflow
- sigma.js: https://www.sigmajs.org/
- sysinfo crate: https://crates.io/crates/sysinfo ; docs: https://docs.rs/sysinfo/latest/sysinfo/struct.Process.html
- egui: https://github.com/emilk/egui ; egui_graphs: https://crates.io/crates/egui_graphs
- Kernel-Process manifest facts (events 1/2/5): https://github.com/microsoft/Tx/blob/master/Generated/Microsoft_Windows_Kernel_Process.cs
- ProcessCommandLineInformation class 60 notes: https://github.com/m417z/ntdoc/blob/main/descriptions/processinfoclass.md ; https://github.com/giampaolo/psutil/issues/1384
- Name collision: https://github.com/Dreamucxe/ProcessLens

Limitations of this research: no hands-on benchmark was run in Phase 0 (no code allowed); bundle-size and 2k-node performance figures are estimates from project documentation and must be validated in Phase 1/2 prototypes.
