//! Baseline read-only process sampler using Tool Help + limited handles.
//!
//! Zero enrichment calls (no class 60 command line, no token/SID lookup, no
//! module/network/service enumeration, no Authenticode verification).

use crate::cache::BoundedLru;
use crate::error::{filetime_to_u64, filetime_to_unix_ms, map_win32_error, win32_code};
use crate::handle::{OwnedHandle, open_process_limited};
use processlens_core::{
    AccessStatus, CpuTracker, Field, ProcessKey, ProcessRecord, TimestampMs, UnavailableReason,
};
use std::collections::BTreeSet;
use std::time::Instant;
use windows::Win32::Foundation::{ERROR_BAD_LENGTH, ERROR_INVALID_PARAMETER, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, PROCESS_NAME_WIN32, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

const PATH_CACHE_CAPACITY: usize = 4_096;
const PATH_BUF_CHARS: usize = 32_768;

/// Error returned when the process snapshot itself cannot be created.
#[derive(Debug, Clone)]
pub struct SampleError {
    pub code: u32,
    pub message: String,
}

impl std::fmt::Display for SampleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "process enumeration failed ({}): {}",
            self.code, self.message
        )
    }
}

impl std::error::Error for SampleError {}

fn entry_name(entry: &PROCESSENTRY32W) -> String {
    let raw = &entry.szExeFile;
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    let name = String::from_utf16_lossy(&raw[..len]);
    if name.is_empty() {
        format!("(pid {})", entry.th32ProcessID)
    } else {
        name
    }
}

/// Reusable baseline process sampler holding a single 32K-UTF16 path scratch
/// buffer, a bounded LRU path cache keyed by verified [`ProcessKey`], and a
/// [`CpuTracker`].
pub struct BaselineSampler {
    cpu: CpuTracker,
    logical_cpus: u32,
    start: Instant,
    path_cache: BoundedLru<ProcessKey, Field<String>>,
    path_buf: Vec<u16>,
}

impl Default for BaselineSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl BaselineSampler {
    pub fn new() -> Self {
        let logical_cpus = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);
        Self {
            cpu: CpuTracker::new(),
            logical_cpus,
            start: Instant::now(),
            path_cache: BoundedLru::new(PATH_CACHE_CAPACITY),
            path_buf: vec![0u16; PATH_BUF_CHARS],
        }
    }

    pub fn logical_cpus(&self) -> u32 {
        self.logical_cpus
    }

    /// Take one baseline process snapshot using only `PROCESS_QUERY_LIMITED_INFORMATION`.
    pub fn sample(&mut self) -> Result<Vec<ProcessRecord>, SampleError> {
        let wall_ms = self.start.elapsed().as_millis() as TimestampMs;

        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.map_err(|e| {
            SampleError {
                code: win32_code(&e),
                message: e.to_string(),
            }
        })?;
        let snapshot = OwnedHandle::new(snapshot);

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut entries: Vec<(u32, u32, String, u32)> = Vec::new();
        let mut ok = unsafe { Process32FirstW(snapshot.raw(), &mut entry) }.is_ok();
        while ok {
            entries.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                entry_name(&entry),
                entry.cntThreads,
            ));
            ok = unsafe { Process32NextW(snapshot.raw(), &mut entry) }.is_ok();
        }
        drop(snapshot);

        let mut records: Vec<ProcessRecord> = Vec::with_capacity(entries.len());
        let mut active_keys: BTreeSet<ProcessKey> = BTreeSet::new();

        for (pid, ppid, name, thread_count) in entries {
            let record = self.inspect_one(pid, ppid, name, thread_count, wall_ms);
            active_keys.insert(record.key);
            records.push(record);
        }

        self.cpu.retain_keys(&active_keys);
        self.path_cache.retain_keys(&active_keys);
        records.sort_by_key(|r| r.key);
        Ok(records)
    }

    fn inspect_one(
        &mut self,
        pid: u32,
        ppid: u32,
        name: String,
        thread_count: u32,
        wall_ms: TimestampMs,
    ) -> ProcessRecord {
        let handle = match open_process_limited(pid) {
            Ok(h) => h,
            Err(reason) => {
                let access = if reason == UnavailableReason::ProcessExited {
                    AccessStatus::ExitedDuringEnumeration
                } else {
                    AccessStatus::AccessDenied
                };
                return ProcessRecord {
                    key: ProcessKey {
                        pid,
                        creation_time_ms: None,
                    },
                    ppid,
                    name,
                    image_path: Field::Unavailable(reason),
                    private_working_set_bytes: Field::Unavailable(reason),
                    working_set_bytes: Field::Unavailable(reason),
                    cpu_percent: Field::Unavailable(reason),
                    access,
                    identity_verified: false,
                    thread_count,
                };
            }
        };

        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let times = unsafe {
            GetProcessTimes(
                handle.raw(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        };

        let (creation_time_ms, cpu_100ns, times_err) = match times {
            Ok(()) => (
                filetime_to_unix_ms(creation),
                Some(filetime_to_u64(kernel).saturating_add(filetime_to_u64(user))),
                None,
            ),
            Err(err) => (None, None, Some(map_win32_error(win32_code(&err)))),
        };

        let key = ProcessKey {
            pid,
            creation_time_ms,
        };
        let identity_verified = key.is_verified();

        let image_path = if identity_verified && let Some(cached) = self.path_cache.get(&key) {
            cached
        } else {
            let mut path_len = self.path_buf.len() as u32;
            let queried = match unsafe {
                QueryFullProcessImageNameW(
                    handle.raw(),
                    PROCESS_NAME_WIN32,
                    PWSTR(self.path_buf.as_mut_ptr()),
                    &mut path_len,
                )
            } {
                Ok(()) => {
                    let s = String::from_utf16_lossy(&self.path_buf[..path_len as usize]);
                    Field::Available(s)
                }
                Err(err) => Field::Unavailable(map_win32_error(win32_code(&err))),
            };
            if identity_verified
                && !matches!(
                    queried,
                    Field::Unavailable(UnavailableReason::ProcessExited)
                )
            {
                self.path_cache.insert(key, queried.clone());
            }
            queried
        };

        let (working_set_bytes, private_working_set_bytes, _commit) = read_memory_counters(&handle);
        drop(handle);

        let cpu_percent = match cpu_100ns {
            Some(ticks) => self.cpu.update(key, ticks, wall_ms, self.logical_cpus),
            None => Field::Unavailable(times_err.unwrap_or(UnavailableReason::AccessDenied)),
        };

        let access = if times_err == Some(UnavailableReason::ProcessExited) {
            AccessStatus::ExitedDuringEnumeration
        } else {
            AccessStatus::Accessible
        };

        ProcessRecord {
            key,
            ppid,
            name,
            image_path,
            private_working_set_bytes,
            working_set_bytes,
            cpu_percent,
            access,
            identity_verified,
            thread_count,
        }
    }
}

fn should_fallback_to_memory_counters_ex(win32_err: u32) -> bool {
    win32_err == ERROR_INVALID_PARAMETER.0 || win32_err == ERROR_BAD_LENGTH.0
}

fn fallback_memory_fields(
    working_set_bytes: u64,
    commit_bytes: u64,
) -> (Field<u64>, Field<u64>, Field<u64>) {
    (
        Field::Available(working_set_bytes),
        Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
        Field::Available(commit_bytes),
    )
}

fn read_memory_counters(handle: &OwnedHandle) -> (Field<u64>, Field<u64>, Field<u64>) {
    let counters_size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: counters_size,
        ..Default::default()
    };
    let res = unsafe {
        GetProcessMemoryInfo(
            handle.raw(),
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2 as *mut PROCESS_MEMORY_COUNTERS,
            counters_size,
        )
    };
    match res {
        Ok(()) => (
            Field::Available(counters.WorkingSetSize as u64),
            Field::Available(counters.PrivateWorkingSetSize as u64),
            Field::Available(counters.PrivateUsage as u64),
        ),
        Err(err) if should_fallback_to_memory_counters_ex(win32_code(&err)) => {
            let ex_size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let mut ex = PROCESS_MEMORY_COUNTERS_EX {
                cb: ex_size,
                ..Default::default()
            };
            let ex_res = unsafe {
                GetProcessMemoryInfo(
                    handle.raw(),
                    &mut ex as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
                    ex_size,
                )
            };
            match ex_res {
                Ok(()) => fallback_memory_fields(ex.WorkingSetSize as u64, ex.PrivateUsage as u64),
                Err(ex_err) => {
                    let reason = map_win32_error(win32_code(&ex_err));
                    (
                        Field::Unavailable(reason),
                        Field::Unavailable(reason),
                        Field::Unavailable(reason),
                    )
                }
            }
        }
        Err(err) => {
            let reason = map_win32_error(win32_code(&err));
            (
                Field::Unavailable(reason),
                Field::Unavailable(reason),
                Field::Unavailable(reason),
            )
        }
    }
}

/// On-demand memory query returning `(working_set_bytes, private_working_set_bytes, commit_bytes)`.
pub fn query_process_memory(pid: u32) -> (Field<u64>, Field<u64>, Field<u64>) {
    match open_process_limited(pid) {
        Ok(handle) => read_memory_counters(&handle),
        Err(reason) => (
            Field::Unavailable(reason),
            Field::Unavailable(reason),
            Field::Unavailable(reason),
        ),
    }
}

/// On-demand image path query using `PROCESS_QUERY_LIMITED_INFORMATION`.
pub fn query_process_image_path(pid: u32) -> Field<String> {
    let handle = match open_process_limited(pid) {
        Ok(h) => h,
        Err(reason) => return Field::Unavailable(reason),
    };
    let mut buf = vec![0u16; PATH_BUF_CHARS];
    let mut len = buf.len() as u32;
    match unsafe {
        QueryFullProcessImageNameW(
            handle.raw(),
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    } {
        Ok(()) => Field::Available(String::from_utf16_lossy(&buf[..len as usize])),
        Err(err) => Field::Unavailable(map_win32_error(win32_code(&err))),
    }
}

/// Verify that `key.pid` still refers to the same process instance identified by
/// `key.creation_time_ms` using only `PROCESS_QUERY_LIMITED_INFORMATION`.
///
/// Unverified keys (`creation_time_ms.is_none()`) cannot be verified by timestamp
/// and are allowed through to preserve existing behavior for inaccessible processes.
pub fn verify_process_identity(key: &ProcessKey) -> Result<(), UnavailableReason> {
    let Some(expected_ms) = key.creation_time_ms else {
        return Ok(());
    };
    let handle = open_process_limited(key.pid)?;
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        GetProcessTimes(
            handle.raw(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .map_err(|err| map_win32_error(win32_code(&err)))?;

    if filetime_to_unix_ms(creation) == Some(expected_ms) {
        Ok(())
    } else {
        Err(UnavailableReason::ProcessExited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

    #[test]
    fn ex2_fallback_triggers_only_on_invalid_parameter_or_bad_length() {
        assert!(should_fallback_to_memory_counters_ex(
            ERROR_INVALID_PARAMETER.0
        ));
        assert!(should_fallback_to_memory_counters_ex(ERROR_BAD_LENGTH.0));
        assert!(!should_fallback_to_memory_counters_ex(
            ERROR_ACCESS_DENIED.0
        ));
    }

    #[test]
    fn fallback_memory_fields_preserve_ws_and_commit_without_faking_private_ws() {
        let (ws, pws, commit) = fallback_memory_fields(4096, 8192);
        assert_eq!(ws, Field::Available(4096));
        assert_eq!(
            pws,
            Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem)
        );
        assert_eq!(commit, Field::Available(8192));
    }
}
