//! RAII Win32 handles and read-only handle-rights enforcement.
//!
//! Security contract:
//! - Baseline ticks, token queries, and class-60 command line requests use ONLY
//!   `PROCESS_QUERY_LIMITED_INFORMATION`.
//! - On-demand module enumeration uses ONLY
//!   `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`, closed immediately.
//! - Write, termination, injection, handle-duplication, quota, and debug rights
//!   are never requested.

use crate::error::{map_win32_error, win32_code};
use processlens_core::UnavailableReason;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};

/// Bitwise OR of every `dwDesiredAccess` mask ever passed to `OpenProcess`.
static RECORDED_ACCESS_MASKS: AtomicU32 = AtomicU32::new(0);

/// Returns the bitwise OR of all `OpenProcess` access masks requested by this
/// process since startup. Used by integration tests to verify the read-only
/// handle-rights contract.
pub fn recorded_access_masks() -> u32 {
    RECORDED_ACCESS_MASKS.load(Ordering::Relaxed)
}

/// Owned Win32 `HANDLE` closed automatically on drop.
pub struct OwnedHandle(HANDLE);

// Win32 process, snapshot, and token handles may be closed on any thread.
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    /// Wrap a raw handle. Does not panic on invalid handles; `Drop` skips them.
    pub fn new(handle: HANDLE) -> Self {
        Self(handle)
    }

    /// Borrow the underlying raw `HANDLE`.
    pub fn raw(&self) -> HANDLE {
        self.0
    }

    /// Returns `true` if the handle is null or `INVALID_HANDLE_VALUE`.
    pub fn is_invalid(&self) -> bool {
        self.0.is_invalid() || self.0.0.is_null()
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn open_process_checked(
    pid: u32,
    access: PROCESS_ACCESS_RIGHTS,
) -> Result<OwnedHandle, UnavailableReason> {
    RECORDED_ACCESS_MASKS.fetch_or(access.0, Ordering::Relaxed);
    let handle = unsafe { OpenProcess(access, false, pid) }
        .map_err(|err| map_win32_error(win32_code(&err)))?;
    Ok(OwnedHandle::new(handle))
}

/// Open a process with ONLY `PROCESS_QUERY_LIMITED_INFORMATION`.
///
/// Used for baseline sampling, token/elevation queries, and class-60 command line.
pub fn open_process_limited(pid: u32) -> Result<OwnedHandle, UnavailableReason> {
    open_process_checked(pid, PROCESS_QUERY_LIMITED_INFORMATION)
}

/// Open a process with ONLY `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`.
///
/// Used exclusively for on-demand module enumeration and closed immediately.
pub fn open_process_for_modules(pid: u32) -> Result<OwnedHandle, UnavailableReason> {
    open_process_checked(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)
}
