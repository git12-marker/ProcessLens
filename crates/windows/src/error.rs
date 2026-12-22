//! Error mapping and FILETIME/Unix timestamp helpers.

use processlens_core::{TimestampMs, UnavailableReason};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{
    CERT_E_CHAINING, CERT_E_REVOCATION_FAILURE, CRYPT_E_NO_REVOCATION_CHECK, ERROR_ACCESS_DENIED,
    ERROR_INVALID_PARAMETER, ERROR_NOT_FOUND, ERROR_PRIVILEGE_NOT_HELD, FILETIME,
};

/// Extract the Win32 error code from a `windows::core::Error`.
///
/// Unwraps `HRESULT_FROM_WIN32` (`0x8007_xxxx`) to its low 16-bit Win32 code.
pub fn win32_code(err: &windows::core::Error) -> u32 {
    let hr = err.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        hr & 0xFFFF
    } else {
        hr
    }
}

/// Map a Win32 error code to a domain [`UnavailableReason`].
pub fn map_win32_error(code: u32) -> UnavailableReason {
    match code {
        x if x == ERROR_ACCESS_DENIED.0 => UnavailableReason::AccessDenied,
        x if x == ERROR_INVALID_PARAMETER.0 || x == ERROR_NOT_FOUND.0 => {
            UnavailableReason::ProcessExited
        }
        x if x == ERROR_PRIVILEGE_NOT_HELD.0 => UnavailableReason::RequiresAdmin,
        other => UnavailableReason::OsError(other),
    }
}

/// Map an HRESULT (such as a `WinVerifyTrust` return code) to [`UnavailableReason`].
pub fn map_hresult_error(hr: u32) -> UnavailableReason {
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        return map_win32_error(hr & 0xFFFF);
    }
    if hr == CERT_E_CHAINING.0 as u32
        || hr == CERT_E_REVOCATION_FAILURE.0 as u32
        || hr == CRYPT_E_NO_REVOCATION_CHECK.0 as u32
    {
        UnavailableReason::ChainNotCached
    } else {
        UnavailableReason::OsError(hr)
    }
}

/// Current wall-clock time as Unix epoch milliseconds.
pub fn now_unix_ms() -> TimestampMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as TimestampMs)
        .unwrap_or(0)
}

/// Combine a Windows `FILETIME` into a raw 100 ns tick count.
pub fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// Convert a Windows `FILETIME` (100 ns ticks since 1601-01-01 UTC) to Unix milliseconds.
///
/// Returns `None` for zero/unset timestamps or out-of-range values.
pub fn filetime_to_unix_ms(ft: FILETIME) -> Option<TimestampMs> {
    const EPOCH_DIFF_100NS: i128 = 116_444_736_000_000_000;
    let raw = filetime_to_u64(ft);
    if raw == 0 {
        return None;
    }
    let unix_ms = ((raw as i128) - EPOCH_DIFF_100NS) / 10_000;
    TimestampMs::try_from(unix_ms).ok()
}
