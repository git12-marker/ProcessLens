//! On-demand token user, session ID, and elevation queries.
//!
//! Uses ONLY `PROCESS_QUERY_LIMITED_INFORMATION` + `TOKEN_QUERY`.

use crate::error::{map_win32_error, win32_code};
use crate::handle::{OwnedHandle, open_process_limited};
use processlens_core::{ElevationLevel, Field, UnavailableReason};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE};
use windows::Win32::Security::{
    GetTokenInformation, IsWellKnownSid, LookupAccountSidW, SID_NAME_USE, TOKEN_ELEVATION,
    TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenElevationType,
    TokenElevationTypeDefault, TokenElevationTypeFull, TokenElevationTypeLimited, TokenUser,
    WinLocalSystemSid,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

/// Summary of a process's user account, session ID, and elevation level.
#[derive(Debug, Clone)]
pub struct TokenSummary {
    pub user: Field<String>,
    pub session_id: Field<u32>,
    pub elevation: Field<ElevationLevel>,
}

/// Returns `true` when the current ProcessLens process is running elevated.
pub fn is_current_process_elevated() -> bool {
    let mut token = HANDLE::default();
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if opened.is_err() {
        return false;
    }
    let token = OwnedHandle::new(token);
    query_token_is_elevated(&token).unwrap_or(false)
}

/// Query user (`DOMAIN\User`), session ID, and elevation level for `pid`.
pub fn query_user_elevation_session(pid: u32) -> TokenSummary {
    let mut raw_session: u32 = 0;
    let session_id = match unsafe { ProcessIdToSessionId(pid, &mut raw_session) } {
        Ok(()) => Field::Available(raw_session),
        Err(err) => Field::Unavailable(map_win32_error(win32_code(&err))),
    };

    let proc_handle = match open_process_limited(pid) {
        Ok(h) => h,
        Err(reason) => {
            return TokenSummary {
                user: Field::Unavailable(reason),
                session_id,
                elevation: Field::Unavailable(reason),
            };
        }
    };

    let mut raw_token = HANDLE::default();
    if let Err(err) = unsafe { OpenProcessToken(proc_handle.raw(), TOKEN_QUERY, &mut raw_token) } {
        let reason = map_win32_error(win32_code(&err));
        return TokenSummary {
            user: Field::Unavailable(reason),
            session_id,
            elevation: Field::Unavailable(reason),
        };
    }
    let token = OwnedHandle::new(raw_token);
    drop(proc_handle);

    let (user, is_system) = query_token_user(&token);
    let elevation = query_token_elevation(&token, is_system);

    TokenSummary {
        user,
        session_id,
        elevation,
    }
}

fn query_token_user(token: &OwnedHandle) -> (Field<String>, bool) {
    let mut needed: u32 = 0;
    let _ = unsafe { GetTokenInformation(token.raw(), TokenUser, None, 0, &mut needed) };
    if needed == 0 {
        return (Field::Unavailable(UnavailableReason::AccessDenied), false);
    }

    // Align buffer for TOKEN_USER (contains a pointer).
    let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
    let mut buf = vec![0usize; words];
    let buf_bytes = (buf.len() * std::mem::size_of::<usize>()) as u32;
    if let Err(err) = unsafe {
        GetTokenInformation(
            token.raw(),
            TokenUser,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            buf_bytes,
            &mut needed,
        )
    } {
        return (
            Field::Unavailable(map_win32_error(win32_code(&err))),
            false,
        );
    }

    let token_user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
    let sid = token_user.User.Sid;
    let is_system = unsafe { IsWellKnownSid(sid, WinLocalSystemSid) }.as_bool();

    let mut name_len: u32 = 0;
    let mut domain_len: u32 = 0;
    let mut sid_use = SID_NAME_USE::default();
    let first = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            None,
            &mut name_len,
            None,
            &mut domain_len,
            &mut sid_use,
        )
    };
    if let Err(err) = first {
        let code = win32_code(&err);
        if code != ERROR_INSUFFICIENT_BUFFER.0 {
            return (Field::Unavailable(map_win32_error(code)), is_system);
        }
    }
    if name_len == 0 {
        return (Field::Unavailable(UnavailableReason::AccessDenied), is_system);
    }

    let mut name_buf = vec![0u16; name_len as usize];
    let mut domain_buf = vec![0u16; domain_len.max(1) as usize];
    if let Err(err) = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            Some(PWSTR(name_buf.as_mut_ptr())),
            &mut name_len,
            Some(PWSTR(domain_buf.as_mut_ptr())),
            &mut domain_len,
            &mut sid_use,
        )
    } {
        return (
            Field::Unavailable(map_win32_error(win32_code(&err))),
            is_system,
        );
    }

    let name = utf16_to_string(&name_buf, name_len as usize);
    let domain = utf16_to_string(&domain_buf, domain_len as usize);
    let formatted = if domain.is_empty() {
        name
    } else {
        format!("{domain}\\{name}")
    };
    (Field::Available(formatted), is_system)
}

fn query_token_is_elevated(token: &OwnedHandle) -> Result<bool, UnavailableReason> {
    let mut elev = TOKEN_ELEVATION::default();
    let mut ret_len: u32 = 0;
    unsafe {
        GetTokenInformation(
            token.raw(),
            TokenElevation,
            Some((&mut elev as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
    }
    .map_err(|err| map_win32_error(win32_code(&err)))?;
    Ok(elev.TokenIsElevated != 0)
}

fn query_token_elevation(token: &OwnedHandle, is_system: bool) -> Field<ElevationLevel> {
    if is_system {
        return Field::Available(ElevationLevel::System);
    }

    let mut elev_type = TOKEN_ELEVATION_TYPE(0);
    let mut ret_len: u32 = 0;
    let res = unsafe {
        GetTokenInformation(
            token.raw(),
            TokenElevationType,
            Some((&mut elev_type as *mut TOKEN_ELEVATION_TYPE).cast()),
            std::mem::size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut ret_len,
        )
    };
    if res.is_ok() {
        let level = match elev_type {
            t if t == TokenElevationTypeFull => ElevationLevel::Elevated,
            t if t == TokenElevationTypeLimited => ElevationLevel::Limited,
            t if t == TokenElevationTypeDefault => match query_token_is_elevated(token) {
                Ok(true) => ElevationLevel::Elevated,
                Ok(false) => ElevationLevel::Standard,
                Err(_) => ElevationLevel::Unknown,
            },
            _ => ElevationLevel::Unknown,
        };
        return Field::Available(level);
    }

    match query_token_is_elevated(token) {
        Ok(true) => Field::Available(ElevationLevel::Elevated),
        Ok(false) => Field::Available(ElevationLevel::Standard),
        Err(reason) => Field::Unavailable(reason),
    }
}

fn utf16_to_string(buf: &[u16], reported_len: usize) -> String {
    let slice = &buf[..reported_len.min(buf.len())];
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
}
