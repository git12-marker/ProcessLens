# ProcessLens — Windows API Validation (Phase 0.1)

> **Scope:** Independent review of each Windows API/interface in the Phase 0 plan and its alternatives, for a read-only, non-admin, 64-bit Windows 10 22H2 / Windows 11 desktop app.
> **Method:** Microsoft Learn documentation, official samples, project documentation, and source code. **[V]** = verified against a primary source (URLs in §8). **[A]** = assumption or engineering estimate that needs a prototype or measurement. Where documentation is silent, this file says so. No capability is invented here.
> The special requirement is applied in §4: **no undocumented API is a critical dependency for core functionality.**

## 1. Summary table

| API / interface | Provides (for us) | Access needed | Documented? | Verdict for v0.1 |
|---|---|---|---|---|
| Tool Help process snapshot | PID, PPID, name, thread count | None | [V] Documented | **Use** — baseline enumeration |
| `GetProcessTimes` | Creation, kernel/user CPU time | `PROCESS_QUERY_LIMITED_INFORMATION` | [V] Documented | **Use** — start time + CPU |
| `GetProcessMemoryInfo` (EX2) | Working set, private WS, commit | `PROCESS_QUERY_LIMITED_INFORMATION` | [V] Documented | **Use** |
| `QueryFullProcessImageNameW` | Executable path | `PROCESS_QUERY_LIMITED_INFORMATION` | [V] Documented | **Use** |
| `NtQueryInformationProcess` ProcessBasicInformation (0) | PEB address (not needed by us directly) | limited info | [V] Documented, not required | **Skip** — Tool Help gives PPID |
| `NtQueryInformationProcess` ProcessCommandLineInformation (60) | Command line string | `PROCESS_QUERY_LIMITED_INFORMATION` | **[V] Not documented on Learn** | **Best-effort only**, isolated, on demand |
| WMI `Win32_Process.CommandLine` | Command line (supported route) | WMI/DCOM + process access | [V] Documented | **Tier 2** on-demand fallback; not in tick |
| PEB read via `ReadProcessMemory` | Command line | `PROCESS_VM_READ` | APIs documented; layout fragile | **Reject** |
| `EnumProcessModulesEx` | Loaded modules | `PROCESS_QUERY_INFORMATION` + `PROCESS_VM_READ` (per sample) | [V] Documented | **Use** on demand for selected process |
| Tool Help module snapshot | Loaded modules (name/path/base/size) | Process access (same family) | [V] Documented | **Fallback** |
| `GetExtendedTcpTable` / `GetExtendedUdpTable` (OWNER_PID) | Endpoints + owner PID | Normal user (no blanket admin requirement documented) | [V] Documented | **Use** on demand |
| `GetOwnerModuleFromTcpEntry`/UDP | Module owning endpoint | Normal user (but empty for system-folder apps) | [V] Documented | Skip in v0.1 |
| SCM: `OpenSCManager`, `EnumServicesStatusEx` | Service name, state, PID | `SC_MANAGER_ENUMERATE_SERVICE` | [V] Documented | **Use** on demand |
| `WinVerifyTrust` (+ WTHelper) | Embedded signature status + signer | Read on file | [V] Documented (helpers have stability warning) | **Use** on demand with offline flags |
| `GetFileVersionInfo` / `VerQueryValue` | CompanyName, version metadata | Read on file | [V] Documented | **Use** (label as metadata) |
| Catalog APIs (`CryptCATAdmin*`, `WTD_CHOICE_CATALOG`) | Catalog-signed system file status | Read on file | [V] Documented | **Tier 2** |
| ETW `Microsoft-Windows-Kernel-Process` | Process start/stop, image load/unload events | Admin or Performance Log Users for session control | [V] Provider documented; IDs from manifest | **Tier 3** opt-in elevated |
| `TerminateProcess` | End a process | `PROCESS_TERMINATE` | [V] Documented | **Not in v0.1** (state-changing) |
| Restart Manager (`RmRegisterResources`, `RmGetList`) | Which processes use a file | Normal user (targeted) | [V] Documented | **Tier 3** |

## 2. Per-API validation

Format: provides · permissions · reliability · documented/supported · compatibility · performance · failure conditions · verdict.

### 2.1 `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)` + `Process32FirstW/NextW`

- **Provides:** `PROCESSENTRY32W`: `th32ProcessID`, `th32ParentProcessID`, `szExeFile`, `cntThreads`, `pcPriClassBase`. Not: creation time, CPU time, memory, session, user, path. [V]
- **Permissions:** A snapshot is a read-only copy; no per-process handle is needed for this list. [V]
- **Reliability:** High. It is the standard documented enumeration path; sysinfo itself uses it. [V]
- **Compatibility:** Stable since Windows 2000 family; x64 works. `szExeFile` is the image name, not a full path. [V]
- **Performance:** One syscall plus iteration; milliseconds for ~1,000 processes. [A] — measure.
- **Failure conditions:** `INVALID_HANDLE_VALUE` (rare resource failure). Names for processes in other sessions are still returned. [A] for the last point.
- **Verdict:** Primary enumeration in v0.1.

### 2.2 `OpenProcess` + `GetProcessTimes`

- **Provides:** creation time (FILETIME), exit time, kernel time, user time (100 ns ticks). Sum of all threads. [V]
- **Permissions:** `PROCESS_QUERY_LIMITED_INFORMATION` (or `PROCESS_QUERY_INFORMATION`) per Microsoft's `GetProcessTimes` page. [V]
- **Reliability:** High for accessible processes. Creation time is the right value for process identity and parent-order checks. [V]/[A]
- **Compatibility:** Stable. `PROCESS_QUERY_LIMITED_INFORMATION` exists since Vista.
- **Performance:** One handle open and one call per process per tick. Batch is acceptable at 1 Hz for ~1,000 processes; opening handles is the main cost. [A] — measure; if it costs too much, consider caching handles for the sampling tick and closing immediately.
- **Failure conditions:** `OpenProcess` fails with `ERROR_ACCESS_DENIED` for protected processes and some other-user/elevated processes; process may exit between snapshot and open (`ERROR_INVALID_PARAMETER`). CPU delta needs two samples; the first tick shows "—" or "new". [V]/[A]
- **CPU formula (ours):** `cpu% = 100 × (Δkernel + Δuser) / (Δwall_100ns × logical_cpu_count)`. Uses `GetSystemTimes` or a monotonic clock for Δwall; document it. Do not promise equality with Task Manager, which uses Processor Utility counters for total CPU. [V]
- **Verdict:** Primary.

### 2.3 `GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX2`

- **Provides:** `WorkingSetSize` (RSS), `PrivateWorkingSetSize`, `PrivateUsage` (commit charge), peak values, page faults. [V]
- **Permissions:** `PROCESS_QUERY_LIMITED_INFORMATION` or `PROCESS_QUERY_INFORMATION`. [V]
- **Reliability:** High. [V]
- **Compatibility:** EX2 is available since Windows 8.1 (v0.1 minimum is Windows 10 22H2, so fine). [A based on documented structure availability]
- **Performance:** Cheap per process; fine at 1 Hz. [A]
- **Failure conditions:** Same access/exit failures as 2.2.
- **Verdict:** Primary. Tier 1 shows **private working set** only (one memory number, clearly defined in a tooltip). Working set and commit are details, Tier 2.

### 2.4 `QueryFullProcessImageNameW`

- **Provides:** Full Win32 path of the main executable. [V]
- **Permissions:** `PROCESS_QUERY_LIMITED_INFORMATION` (listed in the access-rights table). [V]
- **Reliability:** High; the preferred documented path API (better than `GetModuleFileNameEx` for the main image). [V]
- **Compatibility:** Stable since Vista. Handles long paths via size query.
- **Performance:** Low; can be cached per process key for the process lifetime. [A]
- **Failure conditions:** Access denied for protected/higher-integrity processes; process exited. Then `Unavailable(reason)`.
- **Verdict:** Primary; fetch at first observation, not every tick.

### 2.5 `NtQueryInformationProcess` — ProcessBasicInformation (class 0) and ProcessCommandLineInformation (class 60)

There are two very different things here.

**Class 0 (ProcessBasicInformation):** documented legacy API with a stability warning; returns PEB address and `InheritedFromUniqueProcessId`. We don't need it: Tool Help already gives PPID.

**Class 60 (ProcessCommandLineInformation):**
- **Provides:** command line string from the target's PEB process parameters (`RTL_USER_PROCESS_PARAMETERS`). Returned as a `UNICODE_STRING` buffer. [V via community NtDoc and psutil/System Informer sources]
- **Documented?** **No.** Microsoft Learn's `NtQueryInformationProcess` page warns the function "may be altered or unavailable in future versions" and does **not** list class 60. The Windows 8.1+ availability and the `PROCESS_QUERY_LIMITED_INFORMATION` requirement are known from NtDoc, psutil, and System Informer code — not from a Microsoft contract. [V]
- **Permissions:** `PROCESS_QUERY_LIMITED_INFORMATION`. Works for same-user, same-integrity processes without admin; fails for elevated, other-user, and protected processes (that is, `OpenProcess` or the query fails). [V from community sources; behavior consistent with the access model]
- **Reliability:** Practical, widely used, but no compatibility guarantee. It bypasses `ReadProcessMemory`, so it works for some processes where memory reads are blocked. [V from psutil/gopsutil reports]
- **Caveat:** The command line is user-mode process data; a process can change its copy after start. Treat it as "reported command line", not proof of behavior. [V — Microsoft and security sources note PEB modifiability]
- **Compatibility:** Windows 8.1+; not on Windows 7. Failure mode must map to `Unavailable(NotSupportedOnThisSystem)` or `AccessDenied` based on the returned status/error.
- **Performance:** One handle open plus two calls (size + buffer). Cheap, but no reason to run it in the tick. Run it once per selected process, cache until exit.
- **Failure conditions:** Access denied; protected process; process exited; status changed in a future build.
- **Verdict (ADR-018):** **Optional enrichment, not core.** It is never on the critical path: table, origin, children, tree, modules, network, services all work without it. It is isolated in one function in `processlens-windows`, with a feature flag to disable it if a Windows build breaks it. Failure always shows "Unavailable". Phase 1 must include a test that simulates failure and verifies the UI.

### 2.6 Supported alternatives for command-line information

This is the honest answer, per Microsoft's own statements.

**Microsoft's position [V]:** Win32 does not expose another process's command line to user mode as a supported direct API. Raymond Chen ("The Old New Thing") explains why: the command line is data copied into the new process and then forgotten by the OS. WMI's `Win32_Process.CommandLine` exists, and its implementation reads the PEB internally. There is no documented fast path.

| Alternative | Documented/supported | Cost | Limits | Verdict |
|---|---|---|---|---|
| WMI `Win32_Process.CommandLine` (via COM, query by `ProcessId`) | **Yes** [V] Microsoft Learn `Win32_Process` | High first-call cost (COM/WMI initialization, ~hundreds of ms [A]); can query a single PID | Returns null / access denied for other users/elevated processes; WMI service must be healthy; depends on the same PEB data | Tier 2: explicit **"Try supported method (slower)"** button in details when class 60 is unavailable. Never in the 1 Hz tick, never automatic per row. |
| PEB read via `ReadProcessMemory` | APIs documented; struct layout and offsets not a stable contract | Medium; needs `PROCESS_VM_READ` | Fragile across WOW64/x64 and builds; fails on protected processes; adds a more invasive access right | **Rejected** |
| ETW `ProcessStart` event | Provider documented; event IDs from manifest | Admin or Performance Log Users for real-time session | Only for processes started **after** capture begins; not retrospective | Tier 3 (opt-in elevated) |
| Security event 4688 | Documented audit event | Requires audit policy + admin access to log | Not available to a normal app | **Rejected** |

**Conclusion:** there is no reliable, fast, documented way for a standard-user app to read another process's command line at 1 Hz. v0.1 uses class 60 as a clearly labeled best-effort enrichment and offers WMI later as a slower supported-lookup button. The README and UI must state this limit plainly. **Command line is not a critical dependency for any Tier 1 function.**

### 2.7 `EnumProcessModulesEx` (and Tool Help module alternative)

- **Provides:** HMODULE list; with `GetModuleFileNameExW` the full module path; `LIST_MODULES_ALL` includes 32- and 64-bit modules from a 64-bit caller. [V]
- **Permissions:** Microsoft's sample opens with `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`. Whether `PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ` always works is **not documented**; do not rely on it. [V for the sample; A for the "limited" variant]
- **Reliability:** Good for same-user processes, with documented caveats: may fail or return wrong data if the target's module list is corrupted, not yet initialized, or changing during the call. A process created suspended has no modules yet (documented example). [V]
- **Compatibility:** 32-bit caller cannot enumerate 64-bit target modules (`ERROR_PARTIAL_COPY` 299). We ship x64 only. [V]
- **Performance:** Opens a handle and walks the module list; 50–200 ms for 50–1,000 modules is plausible [A — measure]. Called only on demand for the focus process; cache until refresh.
- **Failure conditions:** `ERROR_ACCESS_DENIED` (protected, higher integrity, other user), `ERROR_PARTIAL_COPY`, target exited, or corrupted list. Map to `Unavailable(reason)`; if the call returns success with zero modules, show "None reported" (rare; e.g., suspended process).
- **Tool Help alternative:** `CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid)` + `Module32First/Next` is documented, returns module path and base/size, and retries on `ERROR_BAD_LENGTH` per docs. [V] Use as fallback when `EnumProcessModulesEx` fails with an unexpected error, not as primary.
- **Verdict:** Primary `EnumProcessModulesEx` with `LIST_MODULES_ALL`; fallback Tool Help; both on demand.

### 2.8 `GetExtendedTcpTable` / `GetExtendedUdpTable` (OWNER_PID classes)

- **Provides:** System-wide TCP (IPv4/IPv6) endpoint rows with local/remote address and port, state, owning PID; UDP (IPv4/IPv6) listener rows with local address/port and owning PID. [V]
- **Permissions:** Microsoft documents no blanket admin requirement for owner-PID tables. [V] In practice normal users get PID ownership for all endpoints; process names/users of services may need elevation in other tools. [A/V mix — test on target builds]
- **Reliability:** Good for current endpoints; a snapshot only. The table entry belongs to a PID, not to a process instance; a PID reuse between our snapshot and the table call is theoretically possible. Map by (PID, focus creation time) and mark the list as "observed at hh:mm:ss"; do not merge across time. [A]
- **Compatibility:** Vista+. IPv4 and IPv6 need separate calls with different table classes; buffer can grow between size query and fetch → loop on `ERROR_INSUFFICIENT_BUFFER`. [V from API contract]
- **Performance:** One system-wide table call (thousands of rows on busy systems) [A], filtered client-side by PID. Cheap enough on demand; no need in the 1 Hz tick.
- **Failure conditions:** API error (`ERROR_NOT_SUPPORTED`, insufficient buffer after retries, `ERROR_ACCESS_DENIED`). Non-admin typically sees all PIDs. UDP rows have no remote address or state. "No endpoints" vs "Unavailable" stays distinct.
- **Verdict:** Primary for network. `GetOwnerModuleFromTcpEntry` excluded in v0.1: it returns empty module for system-folder apps when the caller is not an administrator (documented), so it would look broken. [V]

### 2.9 Service Control Manager: `OpenSCManager` + `EnumServicesStatusEx(SC_ENUM_PROCESS_INFO)`

- **Provides:** Per service: name, display name, `SERVICE_STATUS_PROCESS` (`dwCurrentState`, `dwProcessId`, `dwServiceType`, etc.). [V]
- **Permissions:** SCM handle needs `SC_MANAGER_ENUMERATE_SERVICE` (and `SC_MANAGER_CONNECT`); `OpenSCManager` implicitly requests connect. Standard users can normally request this right; hardened or restricted systems may refuse. [V for the rights; A for standard-user success across builds — test]
- **Reliability:** High. Shared service hosts (e.g., `svchost.exe`) map several services to one PID; show all of them. [V]
- **Compatibility:** Stable; `SC_ENUM_PROCESS_INFO` is the documented info level. Use `SERVICE_WIN32` only for v0.1 (drivers are not processes). [V]
- **Performance:** RPC to `services.exe`; can be slow (psutil code comments note "SCM calls are RPC to services.exe, they may be slow"). [V] Call once on demand per Roadmap open; cache 1–2 s or until explicit refresh; never in the tick.
- **Failure conditions:** `OpenSCManager` denied → `Unavailable(AccessDenied)`; `ERROR_MORE_DATA` buffer loop; services with `dwProcessId = 0` mean not running and are ignored for PID mapping.
- **Verdict:** Primary, on demand.

### 2.10 `WinVerifyTrust` (+ `GetFileVersionInfo` / `VerQueryValue`)

- **Provides:** Authenticode verification result; with state data handles, signer and certificate chain helpers (`WTHelperProvDataFromStateData`, `WTHelperGetProvSignerFromChain`, `WTHelperGetProvCertFromChain`). [V]
- **Permissions:** Read access to the file. [V]
- **Reliability:** High for embedded signatures. **Must be configured for offline use** (see §3.3): `WTD_CACHE_ONLY_URL_RETRIEVAL` (0x1000) + `WTD_REVOCATION_CHECK_NONE` (0x10) + `fdwRevocationChecks = WTD_REVOKE_NONE`; `dwUIChoice = WTD_UI_NONE`. `WTD_STATEACTION_VERIFY` must always be paired with `WTD_STATEACTION_CLOSE`. Only `ERROR_SUCCESS` (0) is success. [V]
- **Documented/supported:** Yes. The `WTHelper*` pages carry a "may change or be unavailable" warning; treat signer-name extraction as best effort and fall back to verification status + file metadata. `CryptQueryObject` is deprecated; avoid it. [V]
- **Embedded vs catalog [V]:** `WTD_CHOICE_FILE` verifies embedded signatures only. Catalog-signed files require `CryptCATAdminAcquireContext2` → `CryptCATAdminCalcHashFromFileHandle2` → `CryptCATAdminEnumCatalogFromHash` → `WinVerifyTrust` with `WTD_CHOICE_CATALOG`. Not in v0.1.
- **Error mapping [V]:** `TRUST_E_NOSIGNATURE` (0x800B0100; check `GetLastError` to distinguish unsupported file/type — label as "no embedded signature found"), `CERT_E_UNTRUSTEDROOT` (0x800B0109) / `CERT_E_CHAINING` (0x800B010A) → untrusted chain; `TRUST_E_BAD_DIGEST` (0x80096010) → invalid signature/hash; other errors → verification failed with code, or unavailable if file unreadable.
- **Cold cache:** With cache-only flags, a machine lacking an intermediate certificate shows a chain error. Show "Could not verify offline: certificate chain not in local cache". Do **not** retry with network retrieval. [V for behavior class; A for exact display]
- **Metadata:** `GetFileVersionInfoW` + `VerQueryValueW` for `CompanyName`/`ProductName` is documented and reads the file's version resource. It is not proof of identity; label as "File metadata". [V]
- **Performance:** File hashing and certificate chain building per unique path; cache by (path, size, mtime) with a bounded LRU. [A] Only for focus + ancestors, on demand.
- **Verdict:** Primary for signature status; embedded only in v0.1; catalog verification Tier 2.

### 2.11 ETW `Microsoft-Windows-Kernel-Process`

- **Provides:** Real-time events: task 1 ProcessStart (event IDs 1), 2 ProcessStop (2), 5 ImageLoad, 6 ImageUnload; ProcessStart v1 carries `ProcessID`, `CreateTime`, `ParentProcessID`, `SessionID`, `ImageName`. Provider GUID `{22FB2CD6-0E7B-422B-A0C7-2FAD1FD0E716}`. [V — Microsoft Tx generated code and manifest dumps; Microsoft Learn system providers lists the GUID]
- **Permissions:** Controlling a real-time ETW session requires elevated admin, Performance Log Users, or specific service accounts. [V]
- **Documented/supported:** The provider and ETW APIs are documented; specific event IDs/versions come from the provider manifest and can differ between Windows builds. Always match provider + event ID + version + keyword. [V]
- **Limits:** Events exist only while a capture session runs; **not retrospective**. It cannot tell us about processes started before capture. [V]
- **Performance:** Kernel event rate can be high on busy machines (image loads, thread events if keywords are wrong); enable only process/image keywords. [A]
- **Verdict:** Tier 3 (opt-in elevated mode). Not in v0.1. Do not build any v0.1 acceptance criterion on ETW.

### 2.12 `TerminateProcess` and other state-changing APIs

- **Provides:** Ends a process. **Requires `PROCESS_TERMINATE`.** [V]
- **Verdict:** Not in v0.1. Handle-rights tests must show that ProcessLens never requests `PROCESS_TERMINATE`, `PROCESS_VM_WRITE`, `PROCESS_CREATE_THREAD`, `PROCESS_DUP_HANDLE`, or `SeDebugPrivilege`. Any future action feature is a separate ADR.

### 2.13 Restart Manager (`RmRegisterResources`, `RmGetList`)

- **Provides:** Applications and services using a specific file resource (the documented "which app locks this file" question). [V]
- **Permissions:** No administrator requirement documented for the targeted query; returns limited info. [V]
- **Limits:** Only answers for a given file; not a per-process handle list. [V]
- **Verdict:** Tier 3 for targeted file-lock lookup; system-wide handle enumeration remains out (admin, undocumented layout).

## 3. Cross-cutting API risks

### 3.1 Documented vs undocumented map

| Layer | Undocumented? | Effect if it breaks |
|---|---|---|
| Everything in Tier 1 except command line | **No** | n/a |
| Command line (class 60) | **Yes** (isolated, optional) | Field shows `Unavailable`; everything else works |
| Signature signer-name helpers | Documented, with change warning | Show verification status + file metadata only |
| ETW event IDs (Tier 3) | Manifest-based; may vary by build | Feature off; no effect on v0.1 |
| System-wide handles (Tier 3) | Yes | Not built unless proven |

### 3.2 Access is the main limit, not missing APIs
Most missing data for ordinary users comes from Windows security boundaries (protected processes such as some system/antivirus processes, higher-integrity/elevated processes, other-user processes). The UI reasons are `AccessDenied` and `ProtectedProcess`. Do not call these failures "errors"; they are expected states.

### 3.3 No accidental network from signature checks
This is a security requirement, not only a privacy preference: use cache-only retrieval flags, no revocation network calls, no retry without them. See `SECURITY_REVIEW.md` S2.

### 3.4 Performance assumptions to measure in Phase 1
Not verified in Phase 0.1 (no code allowed) and must be benchmarked:
- Baseline tick for 1,000 processes with per-process handles: target ≤ 50 ms median.
- Module enumeration: target ≤ 150 ms for 50–200 modules typical, ≤ 500 ms for 1,000 modules.
- SCM enumeration: target ≤ 150 ms warm.
- Network table fetch: target ≤ 50 ms.
- Signature verification (cold/warm): measure; keep cache.

## 4. Special requirement: undocumented APIs are not core dependencies

| Core Tier 1 function | Works if class 60 is removed? |
|---|---|
| Process table, search, sort, hierarchy | Yes |
| Parent/child relationships and tree | Yes |
| CPU, memory, start time, path, user | Yes |
| Roadmap origin (except command line text), children | Yes |
| Modules, network, services | Yes |
| Publisher/signature | Yes |
| Trust labels/evidence/why panel | Yes |
| Explorer details | Yes (command line line shows "Unavailable: not supported by this Windows build") |

The only Tier 1 loss would be command-line text. That satisfies the requirement.

## 5. Failure-condition conventions

| Condition | Mapping |
|---|---|
| `ERROR_ACCESS_DENIED` on process open | `Unavailable(AccessDenied)` |
| Access denied where Windows policy marks the process protected | `Unavailable(ProtectedProcess)` when detectable, otherwise `AccessDenied` with the generic explanation |
| Process gone between snapshot and query | `Unavailable(ProcessExited)` |
| API not present / not supported | `Unavailable(NotSupportedOnThisSystem)` |
| Feature excluded from v0.1 | `Unavailable(NotCollectedInThisVersion)` |
| Buffer too small / retryable | Retry loop with bound; after bound → `Unavailable(Timeout)`/`OsError` |
| Unexpected Win32 error | `Unavailable(OsError(code))`; never crash, never show 0 or "None" |
| Empty success result | **Not** unavailable: show "None observed (checked hh:mm:ss)" |

## 6. Results that change Phase 0

1. Replace `sysinfo` with native baseline calls (ADR-014).
2. Command line: class 60 is best effort, isolated, on demand; WMI supported fallback in Tier 2; no PEB read (ADR-018).
3. Signature: offline flags required; always close state; embedded only in v0.1 with honest labels; catalogs Tier 2 (ADR-019).
4. Parent links: "reported by Windows" semantics (ADR-020).
5. Status column removed from v0.1 table (ADR-021).
6. SCM, network, modules and signature are on-demand Roadmap data, not per-tick data (revised architecture).

## 7. Open questions from API validation

- Does `PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ` suffice for `EnumProcessModulesEx` on all supported builds? Test both rights sets in Phase 1/2 and record the result. Use the documented pair by default.
- Does class 60 succeed for every same-user process on Windows 10 22H2 and Windows 11 current? Measure the access-denied rate in tests; record it in release notes.
- Does standard-user SCM enumeration succeed on default Windows 10 22H2 / Windows 11? Test on clean VM.
- Signature: how common are catalog-only executables among running processes on a default system? Test in Phase 2 to decide whether catalog support moves up to Tier 2 priority.

## 8. Sources

- Tool Help snapshots: https://learn.microsoft.com/en-us/windows/win32/toolhelp/snapshots-of-the-system ; `CreateToolhelp32Snapshot`: https://learn.microsoft.com/en-us/windows/win32/api/tlhelp32/nf-tlhelp32-createtoolhelp32snapshot
- `GetProcessTimes`: https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes
- `GetProcessMemoryInfo`: https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-getprocessmemoryinfo
- `QueryFullProcessImageNameW`: https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-queryfullprocessimagenamew
- Process access rights: https://learn.microsoft.com/en-us/windows/win32/procthread/process-security-and-access-rights
- `NtQueryInformationProcess`: https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryinformationprocess
- Class 60 community documentation: https://github.com/m417z/ntdoc/blob/main/descriptions/processinfoclass.md ; psutil issue: https://github.com/giampaolo/psutil/issues/1384
- No supported command-line API: https://devblogs.microsoft.com/oldnewthing/20090223-00?p=19063 ; https://devblogs.microsoft.com/oldnewthing/20091125-00/?p=15923/
- WMI `Win32_Process`: https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process
- `EnumProcessModulesEx`: https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-enumprocessmodulesex ; Tool Help module list: https://learn.microsoft.com/en-us/windows/win32/toolhelp/traversing-the-module-list
- `GetExtendedTcpTable`: https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable ; `GetExtendedUdpTable`: https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedudptable ; `GetOwnerModuleFromTcpEntry`: https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getownermodulefromtcpentry
- `EnumServicesStatusEx`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-enumservicesstatusexa ; service access rights: https://learn.microsoft.com/en-us/windows/win32/services/service-security-and-access-rights
- `WINTRUST_DATA`: https://learn.microsoft.com/en-us/windows/win32/api/wintrust/ns-wintrust-wintrust_data ; PE signature example: https://learn.microsoft.com/en-us/windows/win32/seccrypto/example-c-program--verifying-the-signature-of-a-pe-file
- Catalog APIs: https://learn.microsoft.com/en-us/windows/win32/api/mscat/nf-mscat-cryptcatadminacquirecontext2 ; `WINTRUST_CATALOG_INFO`: https://learn.microsoft.com/en-us/windows/win32/api/wintrust/ns-wintrust-wintrust_catalog_info
- WTHelper helpers: https://learn.microsoft.com/en-us/windows/win32/api/wintrust/nf-wintrust-wthelperprovdatafromstatedata ; https://learn.microsoft.com/en-us/windows/win32/api/wintrust/nf-wintrust-wthelpergetprovsignerfromchain
- Version information: https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-verqueryvaluew
- ETW providers: https://learn.microsoft.com/en-us/windows/win32/etw/system-providers ; controlling sessions: https://learn.microsoft.com/en-us/windows/win32/etw/controlling-event-tracing-sessions ; Kernel-Process event IDs (Microsoft Tx): https://github.com/microsoft/Tx/blob/master/Generated/Microsoft_Windows_Kernel_Process.cs
- Parent spoofing: https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute
- sysinfo source/docs: https://docs.rs/sysinfo/0.40.5/sysinfo/struct.Process.html ; https://docs.rs/sysinfo/latest/x86_64-pc-windows-msvc/src/sysinfo/windows/process.rs.html
- Tauri CSP/IPC: https://v2.tauri.app/security/csp/ ; https://v2.tauri.app/develop/calling-rust/
