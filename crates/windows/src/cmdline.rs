//! Isolated on-demand command-line query using `NtQueryInformationProcess` class 60.
//!
//! Strictly gated behind the `class60` Cargo feature flag and NEVER called during
//! baseline `sample_processes()` ticks. Uses ONLY `PROCESS_QUERY_LIMITED_INFORMATION`.

use processlens_core::{Field, UnavailableReason};

/// Query the command line of `pid` on demand.
///
/// When the `class60` feature is disabled, returns
/// `Field::Unavailable(UnavailableReason::NotCollectedInThisVersion)`.
pub fn query_command_line(pid: u32) -> Field<String> {
    query_command_line_impl(pid)
}

#[cfg(not(feature = "class60"))]
fn query_command_line_impl(_pid: u32) -> Field<String> {
    Field::Unavailable(UnavailableReason::NotCollectedInThisVersion)
}

#[cfg(feature = "class60")]
fn query_command_line_impl(pid: u32) -> Field<String> {
    use crate::handle::open_process_limited;
    use std::ffi::c_void;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{s, w};

    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const STATUS_SUCCESS: i32 = 0;
    const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005_u32 as i32;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
    const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023_u32 as i32;
    const STATUS_ACCESS_DENIED: i32 = 0xC000_0022_u32 as i32;
    const STATUS_INVALID_CID: i32 = 0xC000_000B_u32 as i32;
    const STATUS_PROCESS_IS_TERMINATING: i32 = 0xC000_010A_u32 as i32;
    const STATUS_INVALID_INFO_CLASS: i32 = 0xC000_0003_u32 as i32;
    const STATUS_NOT_IMPLEMENTED: i32 = 0xC000_0002_u32 as i32;
    const MAX_CMDLINE_BYTES: usize = 1024 * 1024; // 1 MiB safety cap

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }

    type NtQueryInformationProcessFn = unsafe extern "system" fn(
        process_handle: HANDLE,
        process_information_class: u32,
        process_information: *mut c_void,
        process_information_length: u32,
        return_length: *mut u32,
    ) -> i32;

    let ntdll = match unsafe { GetModuleHandleW(w!("ntdll.dll")) } {
        Ok(h) => h,
        Err(_) => return Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
    };
    let Some(proc_addr) = (unsafe { GetProcAddress(ntdll, s!("NtQueryInformationProcess")) })
    else {
        return Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
    };
    let nt_query: NtQueryInformationProcessFn = unsafe { std::mem::transmute(proc_addr) };

    let handle = match open_process_limited(pid) {
        Ok(h) => h,
        Err(reason) => return Field::Unavailable(reason),
    };

    // Use Vec<u64> for guaranteed pointer alignment.
    let mut cap_bytes: usize = 1024;
    for _ in 0..4 {
        let words = cap_bytes.div_ceil(std::mem::size_of::<u64>());
        let mut buf = vec![0u64; words];
        let buf_len = (buf.len() * std::mem::size_of::<u64>()) as u32;
        let mut return_len: u32 = 0;

        let status = unsafe {
            nt_query(
                handle.raw(),
                PROCESS_COMMAND_LINE_INFORMATION,
                buf.as_mut_ptr().cast::<c_void>(),
                buf_len,
                &mut return_len,
            )
        };

        if status == STATUS_SUCCESS {
            if buf_len < std::mem::size_of::<UnicodeString>() as u32 {
                return Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
            }
            let us = unsafe { &*(buf.as_ptr() as *const UnicodeString) };
            let byte_len = us.length as usize;
            if byte_len == 0 || us.buffer.is_null() {
                return Field::Available(String::new());
            }
            let buf_start = buf.as_ptr() as usize;
            let buf_end = buf_start + buf_len as usize;
            let str_start = us.buffer as usize;
            let Some(str_end) = str_start.checked_add(byte_len) else {
                return Field::Unavailable(UnavailableReason::OsError(status as u32));
            };
            if str_start < buf_start || str_end > buf_end || !byte_len.is_multiple_of(2) {
                return Field::Unavailable(UnavailableReason::OsError(status as u32));
            }
            let slice = unsafe { std::slice::from_raw_parts(us.buffer, byte_len / 2) };
            return Field::Available(String::from_utf16_lossy(slice));
        }

        if status == STATUS_INFO_LENGTH_MISMATCH
            || status == STATUS_BUFFER_TOO_SMALL
            || status == STATUS_BUFFER_OVERFLOW
        {
            let next = (return_len as usize).max(cap_bytes * 2);
            if next > MAX_CMDLINE_BYTES {
                return Field::Unavailable(UnavailableReason::OsError(status as u32));
            }
            cap_bytes = next;
            continue;
        }

        let reason = match status {
            STATUS_ACCESS_DENIED => UnavailableReason::AccessDenied,
            STATUS_INVALID_CID | STATUS_PROCESS_IS_TERMINATING => UnavailableReason::ProcessExited,
            STATUS_INVALID_INFO_CLASS | STATUS_NOT_IMPLEMENTED => {
                UnavailableReason::NotSupportedOnThisSystem
            }
            other => UnavailableReason::OsError(other as u32),
        };
        return Field::Unavailable(reason);
    }

    Field::Unavailable(UnavailableReason::OsError(STATUS_BUFFER_TOO_SMALL as u32))
}
