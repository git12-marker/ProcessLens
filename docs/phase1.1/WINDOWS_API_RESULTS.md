# Phase 1.1 — Windows API Results

System: Windows 11 Home 10.0.26300 x64, non-elevated user session.
Crate: `prototype/windows` (`processlens-windows`), `windows` crate 0.101.0.

## 1. APIs used

| API | Access requested | Data | Documented |
| --- | --- | --- | --- |
| `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)` | none | process list | yes |
| `Process32FirstW` / `Process32NextW` (`PROCESSENTRY32W`) | none | PID, reported PPID, executable name (`szExeFile`), thread count | yes |
| `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)` | limited query only | handle for the calls below | yes |
| `GetProcessTimes` | handle | creation time (FILETIME), kernel time, user time | yes |
| `GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX2` | handle | `PrivateWorkingSetSize`, `WorkingSetSize` | yes |
| `QueryFullProcessImageNameW` | handle | full executable path | yes |
| `CloseHandle` | — | cleanup | yes |

No undocumented API is used. There is no `NtQueryInformationProcess`, no PEB
reading, no handle table walking, no driver, no debug privilege, no write right
(`PROCESS_TERMINATE`, `PROCESS_VM_*` are never requested).

## 2. Field mapping and handling

| Field | Source | When unavailable |
| --- | --- | --- |
| name, PID, PPID, thread count | Tool Help | always present (PID 0 shows `[System Process]`, name fallback `(pid N)` if empty) |
| executable path | `QueryFullProcessImageNameW` (buffer 32,768 UTF-16 units) | `unavailable` with reason from Win32 error |
| creation time | `GetProcessTimes`, FILETIME → Unix ms: `(ticks − 116444736000000000) / 10000` | `unavailable` + `creation_time_ms: None` |
| private working set / working set | `GetProcessMemoryInfo` EX2 | `unavailable` + per-field reason |
| CPU | delta of `kernel + user` 100 ns ticks over monotonic elapsed ms: `100 × Δcpu / (Δwall_ms × 10 000 × logical_cpus)` | first sample `awaitingNextSample`; inaccessible `accessDenied` |
| access status | derived from `OpenProcess` / `GetProcessTimes` | `accessible`, `accessDenied`, `exitedDuringEnumeration` |

Error-code mapping (`HRESULT_FROM_WIN32` unwrapped to the Win32 code):
`5` → `accessDenied`; `87` (`ERROR_INVALID_PARAMETER`, typical when the process
just exited) → `processExited` / `exitedDuringEnumeration`; anything else →
`osError(code)`. A failure for one process never fails the sample.

A separate `CreateToolhelp32Snapshot` handle is opened per sample and closed by
an RAII guard; every per-process handle is closed explicitly. The CPU tracker is
pruned every sample to the keys present in that sample, so exited processes do
not accumulate.

## 3. Measured behavior

### Enumeration counts (same machine, non-elevated)

- Benchmark baseline (40 runs): 274 processes in every sample;
  138 accessible, **135 access denied**, 1 exited during enumeration.
- Benchmark with 60 extra idle `ping` processes: 334 processes; 198 accessible,
  135 access denied, 1 exited during enumeration.
- Live app sessions: 274–286 processes, of which roughly half are marked
  `locked` (access denied) in the process list.

### What access denied looks like in practice

In a normal user session about **49 %** of processes (135 of 274) could not be
opened with `PROCESS_QUERY_LIMITED_INFORMATION`. Observed examples:
`[System Process]` (0), `System` (4), `Secure System` (92), `Registry` (136),
`Memory Compression`, `csrss.exe`, `wininit.exe`, `winlogon.exe`,
`services.exe`, `lsass.exe`, `LsaIso.exe`, `dwm.exe`, `fontdrvhost.exe`, many
`svchost.exe`, Defender services (`MsMpEng.exe`, `MpDefenderCoreService.exe`,
`NisSrv.exe`), search indexer, several audio/Intel/vendor services, and some
application helpers (`ADESv2*.exe`, `crashpad_handler.exe`).

For those processes the spike still gets PID, reported PPID, name and thread
count from Tool Help, and marks creation time, path, memory and CPU as
`unavailable(accessDenied)`. This validates the "unavailable is not empty"
requirement: the list shows a `locked` badge, the details panel prints an
explicit reason, and no zero values are substituted.

### Exited during enumeration

Every benchmark sample contained exactly one process that could not be opened
because it had already exited between the Tool Help snapshot and the per-PID
query. It was kept in the snapshot with `access: exitedDuringEnumeration` and
`unavailable(processExited)` fields. No crash, no failed sample, no retry loop.

### Live values (sample from the running app)

- `explorer.exe`, PID 6744, identity `6744:1797902769155`, creation time
  12/22/2026 9:26:09 AM, path `C:\Windows\explorer.exe`, accessible, working
  set ~164–178 MB, private working set ~37–52 MB, CPU 0.00–2.11 % of all cores,
  threads 93–115.
- Average enumeration cost and CPU cost: see `PERFORMANCE_REPORT.md`
  (median ~29 ms for 274 processes, ~37 ms for 334 processes on the release
  build).

## 4. Reliability findings

1. **Tool Help is cheap; per-process opening dominates the cost.** The sample
   time scales roughly linearly with process count (~0.11 ms per process
   difference between 274 and 334 processes). The sampler opens every PID
   sequentially in one thread.
2. **Nearly half of the system is not readable without elevation.** A
   non-admin design must treat `unavailable` as a normal, common state, not an
   error path.
3. **Transient processes exist between two API calls.** `OpenProcess` can fail
   with code 87 for a PID that Tool Help just returned. Handling this per
   process is required.
4. **Reported PPID often points to a process that is already gone.** For
   `explorer.exe` the reported parent PID 6680 was absent; for a spawned
   `PING.EXE` (PID 17068) the reported parent 17388 was absent. Ghost parent
   handling is therefore not an edge case.
5. **Short-lived children can appear within one sample.** The spawned `PING.EXE`
   produced a `conhost.exe` child whose creation time was 21 ms after ping's;
   the timestamp-order check correctly classified that link as inferred
   ("timestamps too close") rather than reported.
6. **CPU needs two samples per process.** The first sample returns
   `awaitingNextSample` (not 0). The CPU tracker produced available CPU values
   for all accessible processes from the second sample onward (138 of 274 in
   the baseline benchmark).
7. **Running from a release build matters.** Debug builds were not measured;
   all numbers in the performance report are release builds.

## 5. Known gaps in the native layer (spike scope)

- Command line (ADR-018, best effort) and executable signature are not
  collected. Command line is not available through these documented APIs
  without reading the target PEB (fragile and needs more access); it remains a
  future decision.
- CPU is a system-wide share (0–100 % of all logical CPUs), not per-core.
- Memory is sampled, not tracked continuously; very short-lived processes can
  be missed entirely between ticks (no ETW/kernel provider in the spike).
- A process that is inaccessible keeps a partial record; its identity falls
  back to `pid:unknown` (see `PROCESS_IDENTITY_VALIDATION.md`).
