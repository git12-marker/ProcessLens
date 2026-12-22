//! On-demand Windows service enumeration via the Service Control Manager (SCM).

use crate::error::{map_win32_error, now_unix_ms, win32_code};
use processlens_core::{Field, ServiceEntry, ServiceList, UnavailableReason};
use windows::Win32::Foundation::ERROR_MORE_DATA;
use windows::Win32::System::Services::{
    CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, SC_ENUM_PROCESS_INFO, SC_HANDLE,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START, SERVICE_BOOT_START, SERVICE_CONTINUE_PENDING,
    SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_PAUSE_PENDING, SERVICE_PAUSED,
    SERVICE_QUERY_CONFIG, SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATE_ALL,
    SERVICE_STOP_PENDING, SERVICE_STOPPED, SERVICE_SYSTEM_START, SERVICE_WIN32,
};
use windows::core::{PCWSTR, PWSTR};

const MAX_BUFFER_BYTES: usize = 16 * 1024 * 1024; // 16 MiB safety cap
const MAX_ITERATIONS: usize = 8;

/// RAII wrapper for a Service Control Manager or service handle.
struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseServiceHandle(self.0);
            }
        }
    }
}

/// Enumerate Win32 services hosted by `pid`.
///
/// Entries with `dwProcessId == 0` are ignored.
pub fn collect_services(pid: u32) -> Field<ServiceList> {
    let checked_at_ms = now_unix_ms();
    if pid == 0 {
        return Field::Available(ServiceList {
            items: Vec::new(),
            checked_at_ms,
            source: "EnumServicesStatusExW (SCM)".into(),
        });
    }

    let scm = match unsafe {
        OpenSCManagerW(
            PCWSTR::null(),
            PCWSTR::null(),
            SC_MANAGER_ENUMERATE_SERVICE,
        )
    } {
        Ok(h) => ScHandle(h),
        Err(err) => return Field::Unavailable(map_win32_error(win32_code(&err))),
    };

    let mut items = Vec::new();
    let mut resume_handle: u32 = 0;
    let mut buf_bytes: usize = 64 * 1024;
    let mut buf: Vec<u64> = vec![0u64; buf_bytes.div_ceil(std::mem::size_of::<u64>())];

    for _ in 0..MAX_ITERATIONS {
        let mut bytes_needed: u32 = 0;
        let mut services_returned: u32 = 0;
        let byte_len = buf.len() * std::mem::size_of::<u64>();
        let byte_slice =
            unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<u8>(), byte_len) };

        let res = unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                Some(byte_slice),
                &mut bytes_needed,
                &mut services_returned,
                Some(&mut resume_handle),
                PCWSTR::null(),
            )
        };

        let more_data = match res {
            Ok(()) => false,
            Err(err) => {
                let code = win32_code(&err);
                if code == ERROR_MORE_DATA.0 {
                    true
                } else {
                    return Field::Unavailable(map_win32_error(code));
                }
            }
        };

        let count = services_returned as usize;
        let max_count = byte_len / std::mem::size_of::<ENUM_SERVICE_STATUS_PROCESSW>();
        let entries = unsafe {
            std::slice::from_raw_parts(
                buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                count.min(max_count),
            )
        };

        for svc in entries {
            let svc_pid = svc.ServiceStatusProcess.dwProcessId;
            if svc_pid == 0 || svc_pid != pid {
                continue;
            }
            let service_name = pwstr_to_string(svc.lpServiceName);
            let display_name = pwstr_to_string(svc.lpDisplayName);
            let state = service_state_name(svc.ServiceStatusProcess.dwCurrentState).to_string();
            let start_type = query_start_type(&scm, svc.lpServiceName);
            items.push(ServiceEntry {
                service_name,
                display_name,
                state,
                start_type,
            });
        }

        if !more_data {
            break;
        }
        let next_bytes = (bytes_needed as usize).max(buf_bytes * 2);
        if next_bytes > MAX_BUFFER_BYTES {
            return Field::Unavailable(UnavailableReason::OsError(ERROR_MORE_DATA.0));
        }
        buf_bytes = next_bytes;
        buf.resize(buf_bytes.div_ceil(std::mem::size_of::<u64>()), 0);
    }

    items.sort_by(|a, b| {
        a.service_name
            .to_ascii_lowercase()
            .cmp(&b.service_name.to_ascii_lowercase())
    });

    Field::Available(ServiceList {
        items,
        checked_at_ms,
        source: "EnumServicesStatusExW (SCM)".into(),
    })
}

fn query_start_type(scm: &ScHandle, service_name: PWSTR) -> Option<String> {
    if service_name.is_null() {
        return None;
    }
    let svc = unsafe { OpenServiceW(scm.0, PCWSTR(service_name.0), SERVICE_QUERY_CONFIG) }.ok()?;
    let svc = ScHandle(svc);

    let mut needed: u32 = 0;
    let _ = unsafe { QueryServiceConfigW(svc.0, None, 0, &mut needed) };
    if needed == 0 || needed as usize > 64 * 1024 {
        return None;
    }
    let words = (needed as usize).div_ceil(std::mem::size_of::<u64>());
    let mut buf = vec![0u64; words];
    let buf_bytes = (buf.len() * std::mem::size_of::<u64>()) as u32;
    unsafe {
        QueryServiceConfigW(
            svc.0,
            Some(buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW),
            buf_bytes,
            &mut needed,
        )
    }
    .ok()?;
    let cfg = unsafe { &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW) };
    Some(start_type_name(cfg.dwStartType).to_string())
}

fn service_state_name(state: windows::Win32::System::Services::SERVICE_STATUS_CURRENT_STATE) -> &'static str {
    match state {
        SERVICE_STOPPED => "STOPPED",
        SERVICE_START_PENDING => "START_PENDING",
        SERVICE_STOP_PENDING => "STOP_PENDING",
        SERVICE_RUNNING => "RUNNING",
        SERVICE_CONTINUE_PENDING => "CONTINUE_PENDING",
        SERVICE_PAUSE_PENDING => "PAUSE_PENDING",
        SERVICE_PAUSED => "PAUSED",
        _ => "UNKNOWN",
    }
}

fn start_type_name(start: windows::Win32::System::Services::SERVICE_START_TYPE) -> &'static str {
    match start {
        SERVICE_BOOT_START => "BOOT_START",
        SERVICE_SYSTEM_START => "SYSTEM_START",
        SERVICE_AUTO_START => "AUTO_START",
        SERVICE_DEMAND_START => "DEMAND_START",
        SERVICE_DISABLED => "DISABLED",
        _ => "UNKNOWN",
    }
}

fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { ptr.to_string() }.unwrap_or_default()
}
