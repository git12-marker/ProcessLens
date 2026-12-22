//! Offline, cache-only Authenticode embedded signature verification and PE
//! version-resource metadata reader.
//!
//! Security & privacy contract:
//! - Zero network calls. `WinVerifyTrust` always runs with `WTD_UI_NONE`,
//!   `WTD_REVOKE_NONE`, and `WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`.
//! - Never retries with network retrieval or revocation-check flags.
//! - `WTD_STATEACTION_CLOSE` is always executed by an RAII `Drop` guard.

use crate::error::{map_win32_error, now_unix_ms};
use processlens_core::{FileMetadata, Field, SignatureInfo, SignatureStatus, UnavailableReason};
use std::ffi::c_void;
use std::time::UNIX_EPOCH;
use windows::Win32::Foundation::{
    CERT_E_CHAINING, CERT_E_EXPIRED, CERT_E_REVOCATION_FAILURE, CERT_E_REVOKED,
    CERT_E_UNTRUSTEDROOT, CRYPT_E_NO_REVOCATION_CHECK, ERROR_SUCCESS, HANDLE, HWND,
    TRUST_E_BAD_DIGEST, TRUST_E_EXPLICIT_DISTRUST, TRUST_E_NOSIGNATURE,
    TRUST_E_SUBJECT_FORM_UNKNOWN, TRUST_E_SUBJECT_NOT_TRUSTED,
};
use windows::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_ISSUER_FLAG, CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::core::{GUID, PCWSTR};

/// RAII guard guaranteeing `WinVerifyTrust` state data is always closed with
/// `WTD_STATEACTION_CLOSE`.
struct WinTrustStateGuard {
    state_data: HANDLE,
    action_guid: GUID,
}

impl WinTrustStateGuard {
    fn new(state_data: HANDLE, action_guid: GUID) -> Self {
        Self {
            state_data,
            action_guid,
        }
    }

    fn handle(&self) -> HANDLE {
        self.state_data
    }
}

impl Drop for WinTrustStateGuard {
    fn drop(&mut self) {
        if self.state_data.is_invalid() || self.state_data.0.is_null() {
            return;
        }
        let mut close_data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwStateAction: WTD_STATEACTION_CLOSE,
            hWVTStateData: self.state_data,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
            ..Default::default()
        };
        unsafe {
            let _ = WinVerifyTrust(
                HWND::default(),
                &mut self.action_guid,
                (&mut close_data as *mut WINTRUST_DATA).cast::<c_void>(),
            );
        }
    }
}

/// File metadata fingerprint `(file_size_bytes, mtime_unix_ms)` for cache keying.
pub fn file_fingerprint(path: &str) -> Option<(u64, i64)> {
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Some((size, mtime_ms))
}

/// Verify the embedded Authenticode signature of `path` strictly offline
/// (cache-only, no revocation network lookups, no UI).
pub fn verify_embedded_signature(path: &str) -> Field<SignatureInfo> {
    let checked_at_ms = now_unix_ms();
    if path.is_empty() {
        return Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
    }

    let wide_path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide_path.as_ptr()),
        ..Default::default()
    };

    let mut action_guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 {
            pFile: &mut file_info,
        },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };

    let status_code = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action_guid,
            (&mut data as *mut WINTRUST_DATA).cast::<c_void>(),
        )
    };
    let guard = WinTrustStateGuard::new(data.hWVTStateData, action_guid);
    let hr = status_code as u32;

    let (subject, issuer) = extract_signer_names(guard.handle());
    drop(guard);

    let (status, note) = classify_wintrust_status(hr);
    let signer = match &subject {
        Some(name) if !name.is_empty() => Field::Available(name.clone()),
        _ => match status {
            SignatureStatus::NoEmbeddedSignature => {
                Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem)
            }
            SignatureStatus::ChainNotCached => {
                Field::Unavailable(UnavailableReason::ChainNotCached)
            }
            _ => Field::Unavailable(UnavailableReason::OsError(hr)),
        },
    };

    Field::Available(SignatureInfo {
        status,
        signer,
        subject,
        issuer,
        checked_at_ms,
        cache_only: true,
        note,
        technical_code: if hr == ERROR_SUCCESS.0 {
            None
        } else {
            Some(hr)
        },
    })
}

fn classify_wintrust_status(hr: u32) -> (SignatureStatus, String) {
    match hr {
        x if x == ERROR_SUCCESS.0 => (
            SignatureStatus::EmbeddedVerified,
            "Embedded Authenticode signature verified offline using local cache.".into(),
        ),
        x if x == TRUST_E_NOSIGNATURE.0 as u32
            || x == TRUST_E_SUBJECT_FORM_UNKNOWN.0 as u32 =>
        {
            (
                SignatureStatus::NoEmbeddedSignature,
                "No embedded Authenticode signature was found in this file. Catalog signatures are not checked offline.".into(),
            )
        }
        x if x == CERT_E_UNTRUSTEDROOT.0 as u32
            || x == TRUST_E_EXPLICIT_DISTRUST.0 as u32
            || x == TRUST_E_SUBJECT_NOT_TRUSTED.0 as u32 =>
        {
            (
                SignatureStatus::UntrustedChain,
                "The embedded signature chain is not trusted by the local certificate store.".into(),
            )
        }
        x if x == CERT_E_CHAINING.0 as u32
            || x == CERT_E_REVOCATION_FAILURE.0 as u32
            || x == CRYPT_E_NO_REVOCATION_CHECK.0 as u32 =>
        {
            (
                SignatureStatus::ChainNotCached,
                "The signing certificate chain was not available in the local cache (offline mode makes no network calls).".into(),
            )
        }
        x if x == TRUST_E_BAD_DIGEST.0 as u32
            || x == CERT_E_EXPIRED.0 as u32
            || x == CERT_E_REVOKED.0 as u32 =>
        {
            (
                SignatureStatus::Invalid,
                "The embedded signature failed integrity, expiration, or revocation checks.".into(),
            )
        }
        other => (
            SignatureStatus::Unavailable,
            format!("Offline signature verification did not complete (code 0x{other:08X})."),
        ),
    }
}

fn extract_signer_names(state_data: HANDLE) -> (Option<String>, Option<String>) {
    if state_data.is_invalid() || state_data.0.is_null() {
        return (None, None);
    }
    let prov_data = unsafe { WTHelperProvDataFromStateData(state_data) };
    if prov_data.is_null() {
        return (None, None);
    }
    let signer = unsafe { WTHelperGetProvSignerFromChain(prov_data, 0, false, 0) };
    if signer.is_null() {
        return (None, None);
    }
    let prov_cert = unsafe { WTHelperGetProvCertFromChain(signer, 0) };
    if prov_cert.is_null() {
        return (None, None);
    }
    let cert_ctx = unsafe { (*prov_cert).pCert };
    if cert_ctx.is_null() {
        return (None, None);
    }

    let subject = cert_name(cert_ctx, 0);
    let issuer = cert_name(cert_ctx, CERT_NAME_ISSUER_FLAG);
    (subject, issuer)
}

fn cert_name(cert_ctx: *const CERT_CONTEXT, flags: u32) -> Option<String> {
    let needed =
        unsafe { CertGetNameStringW(cert_ctx, CERT_NAME_SIMPLE_DISPLAY_TYPE, flags, None, None) };
    if needed <= 1 {
        return None;
    }
    let mut buf = vec![0u16; needed as usize];
    let written = unsafe {
        CertGetNameStringW(
            cert_ctx,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            flags,
            None,
            Some(&mut buf),
        )
    };
    if written <= 1 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    if s.is_empty() { None } else { Some(s) }
}

/// Read PE version-resource strings (`CompanyName`, `ProductName`,
/// `FileDescription`, `FileVersion`) for `path`.
pub fn read_file_metadata(path: &str) -> Field<FileMetadata> {
    if path.is_empty() {
        return Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
    }
    let wide_path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut handle: u32 = 0;
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), Some(&mut handle)) };
    if size == 0 {
        let code = unsafe { windows::Win32::Foundation::GetLastError() }.0;
        return if code == 0 {
            Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem)
        } else {
            Field::Unavailable(map_win32_error(code))
        };
    }
    if size as usize > 16 * 1024 * 1024 {
        return Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem);
    }

    let mut data = vec![0u8; size as usize];
    if let Err(err) = unsafe {
        GetFileVersionInfoW(
            PCWSTR(wide_path.as_ptr()),
            Some(handle),
            size,
            data.as_mut_ptr().cast::<c_void>(),
        )
    } {
        return Field::Unavailable(map_win32_error(crate::error::win32_code(&err)));
    }

    let prefixes = translation_prefixes(&data);
    let company_name = query_first_string(&data, &prefixes, "CompanyName");
    let product_name = query_first_string(&data, &prefixes, "ProductName");
    let file_description = query_first_string(&data, &prefixes, "FileDescription");
    let file_version = query_first_string(&data, &prefixes, "FileVersion");

    Field::Available(FileMetadata {
        company_name,
        product_name,
        file_description,
        file_version,
    })
}

fn translation_prefixes(data: &[u8]) -> Vec<String> {
    let mut prefixes = Vec::new();
    let sub: Vec<u16> = "\\VarFileInfo\\Translation"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut ptr: *mut c_void = std::ptr::null_mut();
    let mut len: u32 = 0;
    let ok = unsafe {
        VerQueryValueW(
            data.as_ptr().cast::<c_void>(),
            PCWSTR(sub.as_ptr()),
            &mut ptr,
            &mut len,
        )
    }
    .as_bool();
    if ok && !ptr.is_null() && len >= 4 {
        let pairs = (len as usize) / 4;
        let words = unsafe { std::slice::from_raw_parts(ptr as *const u16, pairs * 2) };
        for pair in words.chunks_exact(2) {
            let lang = pair[0];
            let codepage = pair[1];
            prefixes.push(format!("{lang:04x}{codepage:04x}"));
        }
    }
    for fallback in ["040904b0", "040904e4", "000004b0"] {
        if !prefixes.iter().any(|p| p.eq_ignore_ascii_case(fallback)) {
            prefixes.push(fallback.to_string());
        }
    }
    prefixes
}

fn query_first_string(data: &[u8], prefixes: &[String], key: &str) -> Option<String> {
    for prefix in prefixes {
        let sub_str = format!("\\StringFileInfo\\{prefix}\\{key}");
        let sub: Vec<u16> = sub_str.encode_utf16().chain(std::iter::once(0)).collect();
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        let ok = unsafe {
            VerQueryValueW(
                data.as_ptr().cast::<c_void>(),
                PCWSTR(sub.as_ptr()),
                &mut ptr,
                &mut len,
            )
        }
        .as_bool();
        if ok && !ptr.is_null() && len > 0 {
            let slice = unsafe { std::slice::from_raw_parts(ptr as *const u16, len as usize) };
            let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            let value = String::from_utf16_lossy(&slice[..nul]).trim().to_string();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}
