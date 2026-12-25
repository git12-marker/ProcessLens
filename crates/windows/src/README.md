# crates/windows/src

## Overview
Native read-only Windows implementation (`processlens-windows`) of `processlens_core::SystemInspector`. Collects process baselines via ToolHelp and `GetProcessMemoryInfo`, plus lazy per-process enrichment for command lines, tokens, modules, network endpoints, services, PE version metadata, and offline embedded Authenticode signatures.

## Interface
- `[Cargo.toml:processlens-windows]` Depends on `processlens-core` and `windows = "0.101"`; features `default = ["class60"]` and `class60 = []` gate `NtQueryInformationProcess` class 60 command-line querying (`Win32_Security_Cryptography_Catalog` and `Win32_Security_Cryptography_Sip` are required by `windows 0.101` to expose `WTHelperProvDataFromStateData` and `WTHelperGetProvSignerFromChain`).
- `[lib.rs:WindowsInspector]` Implements `Default` and `SystemInspector` (`capabilities`, `sample_processes`, `quick_detail`, `modules`, `network_endpoints`, `services`, `verify_signature`), plus `new`, `enrichment_call_counts`, and `logical_cpus`. Re-exports `SampleError`, `recorded_access_masks`, and `EnrichmentCallCounts`.
- `[baseline.rs]` `SampleError`, `BaselineSampler` (`new`, `logical_cpus`, `sample`), `query_process_memory`, `query_process_image_path`.
- `[cache.rs]` `BoundedLru<K, V>` (`new`, `len`, `is_empty`, `get`, `insert`, `remove`, `retain_keys`, `clear`).
- `[cmdline.rs]` `query_command_line(pid: u32) -> Field<String>`.
- `[error.rs]` `win32_code`, `map_win32_error`, `map_hresult_error`, `now_unix_ms`, `filetime_to_u64`, `filetime_to_unix_ms`.
- `[handle.rs]` `recorded_access_masks`, `OwnedHandle` (`new`, `raw`, `is_invalid`, `Drop`), `open_process_limited` (`PROCESS_QUERY_LIMITED_INFORMATION`), `open_process_for_modules` (`PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`).
- `[modules.rs]` `collect_modules(pid: u32) -> Field<ModuleList>` (`EnumProcessModulesEx(LIST_MODULES_ALL)` with ToolHelp fallback; `company_name` always `None`).
- `[network.rs]` `collect_network_endpoints(pid: u32) -> Field<EndpointList>` (`GetExtendedTcpTable` / `GetExtendedUdpTable` for IPv4/IPv6).
- `[services.rs]` `collect_services(pid: u32) -> Field<ServiceList>` (`OpenSCManagerW(SC_MANAGER_ENUMERATE_SERVICE)`, `EnumServicesStatusExW`, `QueryServiceConfigW`).
- `[signature.rs]` `file_fingerprint`, `verify_embedded_signature` (`WinVerifyTrust` with `WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`), `read_file_metadata` (`GetFileVersionInfoW` / `VerQueryValueW`).
- `[token.rs]` `TokenSummary`, `is_current_process_elevated`, `query_user_elevation_session`.

## Invariants
- `[handle.rs:open_process_checked]` Always calls `OpenProcess` with `bInheritHandle = false`. Exported openers allow only `PROCESS_QUERY_LIMITED_INFORMATION` or `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`; `RECORDED_ACCESS_MASKS` records requested masks via `fetch_or` for test verification.
- `[lib.rs:WindowsInspector::verify_signature]` Never accepts a caller-supplied path; resolves image paths strictly from `known_paths` or `query_process_image_path(key.pid)`.
- `[lib.rs:WindowsInspector::sample_processes]` Performs zero enrichment calls (`cmdline`, `token`, `modules`, `network`, `services`, `signature`); `quick_detail` only peeks `signature_cache` and never triggers `WinVerifyTrust`.
- `[lib.rs:FILE_CACHE_CAPACITY]` / `[lib.rs:DETAIL_CACHE_CAPACITY]` `signature_cache` and `metadata_cache` cap at `2_000` entries keyed by `(path.to_ascii_lowercase(), size, mtime_ms)` with no TTL; `modules_cache`, `network_cache`, `services_cache`, and `quick_detail_cache` cap at `512` entries keyed by `ProcessKey` and prune on `sample_processes()`.
- `[baseline.rs:BaselineSampler]` Caps `path_cache` at `4_096` entries and path buffers at `32_768` UTF-16 code units; caches paths only for verified keys when error is not `ProcessExited`; drops snapshot handle before per-process queries.
- `[cache.rs:BoundedLru]` Pure-std, zero-`unsafe` index-linked LRU with no TTL; `capacity == 0` makes `insert` a no-op.
- `[cmdline.rs:query_command_line_impl]` Under `feature = "class60"`, caps buffer at `1 MiB` (`4` retries), validates `UNICODE_STRING` slice bounds and even byte length before creating UTF-16 slice; returns `NotCollectedInThisVersion` when disabled.
- `[modules.rs]` Caps PSAPI module count at `8_192`, retries at `4`, path buffer at `32_768` UTF-16 code units; skips ToolHelp fallback on `ProcessExited` and returns the original PSAPI error if both fail; deduplicates case-insensitively by path or base address.
- `[network.rs]` Retries up to `6` times up to `64 MiB` (`u32`-aligned); clamps slice counts via `offset_of!` and `saturating_sub`; returns partial results if at least one of TCP4/TCP6/UDP4/UDP6 succeeds.
- `[services.rs]` Returns empty `ServiceList` immediately for `pid == 0`; caps `EnumServicesStatusExW` buffer at `16 MiB` and `8` iterations (returning partial results on `ERROR_MORE_DATA` past iteration 8); caps `QueryServiceConfigW` at `64 KiB`; closes handles via `ScHandle::drop`.
- `[signature.rs:WTD_CACHE_ONLY_URL_RETRIEVAL]` Strictly offline (`WTD_UI_NONE`, `WTD_REVOKE_NONE`, `WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`, `cache_only: true`); `WinTrustStateGuard::drop` always invokes `WTD_STATEACTION_CLOSE`. Caps version info buffer at `16 MiB`. Inspects signer index `0` and cert index `0` only.
- `[token.rs:query_user_elevation_session]` Queries `ProcessIdToSessionId` independently so `session_id` can succeed when token open fails; maps `WinLocalSystemSid` directly to `ElevationLevel::System`.
- `[error.rs:filetime_to_unix_ms]` Returns `None` for zero `FILETIME` or `i64` overflow.

## Side Effects
- `[handle.rs:open_process_checked]` Atomically ORs requested access mask bits into process-global `RECORDED_ACCESS_MASKS` (`AtomicU32`) and calls Win32 `OpenProcess`; `[handle.rs:OwnedHandle::drop]` calls `CloseHandle`.
- `[lib.rs:WindowsInspector]` Mutates internal LRU caches, `known_paths`, `last_snapshot`, and `AtomicEnrichmentCounts` (`Ordering::Relaxed`); reads elevation once on `new()`.
- `[baseline.rs]` / `[cmdline.rs]` / `[modules.rs]` / `[token.rs]` Read-only Win32 process/snapshot/token/module queries (`CreateToolhelp32Snapshot`, `OpenProcess`, `GetProcessTimes`, `QueryFullProcessImageNameW`, `GetProcessMemoryInfo`, `NtQueryInformationProcess` class 60 via `ntdll.dll`, `EnumProcessModulesEx`, `GetModuleFileNameExW`, `GetModuleInformation`, `OpenProcessToken`, `GetTokenInformation`, `LookupAccountSidW`, `ProcessIdToSessionId`).
- `[network.rs]` Reads OS owner-PID tables via `GetExtendedTcpTable`/`GetExtendedUdpTable` (zero network traffic).
- `[services.rs]` Opens/closes read-only SCM and service handles via `OpenSCManagerW`, `OpenServiceW`, `EnumServicesStatusExW`, `QueryServiceConfigW`, `CloseServiceHandle`.
- `[signature.rs]` Stats executable files (`std::fs::metadata`), runs strictly offline `WinVerifyTrust` against local certificate cache, and reads PE version resources (`GetFileVersionInfoSizeW`/`GetFileVersionInfoW`/`VerQueryValueW`).
- `[error.rs:now_unix_ms]` Reads wall-clock time via `SystemTime::now()`.

## Verification
- Run: `cargo test -p processlens-windows`
