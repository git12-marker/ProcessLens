//! Offline, cache-only Authenticode embedded signature verification and PE
//! version-resource metadata reader.
//!
//! Security & privacy contract:
//! - Zero network calls. `WinVerifyTrust` always runs with `WTD_UI_NONE`,
//!   `WTD_REVOKE_NONE`, and `WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE`.
//! - Never retries with network retrieval or revocation-check flags.
//! - `WTD_STATEACTION_CLOSE` is always executed by an RAII `Drop` guard.

use crate::error::{map_win32_error, now_unix_ms};
use processlens_core::{Field, FileMetadata, SignatureInfo, SignatureStatus, UnavailableReason};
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

    let mut data = alloc_version_info_buffer(size as usize);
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

    let valid_bytes = size as usize;
    let prefixes = translation_prefixes(&data, valid_bytes);
    let company_name = query_first_string(&data, valid_bytes, &prefixes, "CompanyName");
    let product_name = query_first_string(&data, valid_bytes, &prefixes, "ProductName");
    let file_description = query_first_string(&data, valid_bytes, &prefixes, "FileDescription");
    let file_version = query_first_string(&data, valid_bytes, &prefixes, "FileVersion");

    Field::Available(FileMetadata {
        company_name,
        product_name,
        file_description,
        file_version,
    })
}

fn alloc_version_info_buffer(size_bytes: usize) -> Vec<u32> {
    let words = size_bytes.div_ceil(std::mem::size_of::<u32>());
    vec![0u32; words.max(1)]
}

/// Validate that `[ptr, ptr + byte_len)` lies within the initialized `valid_bytes`
/// prefix of `buf`, and return a byte slice derived strictly from `buf`'s provenance.
fn read_bytes_in_buffer(
    buf: &[u32],
    valid_bytes: usize,
    ptr: *const c_void,
    byte_len: usize,
) -> Option<&[u8]> {
    if ptr.is_null() {
        return None;
    }
    let buf_bytes_len = buf.len().checked_mul(std::mem::size_of::<u32>())?;
    let bound_bytes = valid_bytes.min(buf_bytes_len);
    let offset = ptr.addr().checked_sub(buf.as_ptr().addr())?;
    let end = offset.checked_add(byte_len)?;
    if end > bound_bytes {
        return None;
    }
    // SAFETY: `buf` is a live, initialized `&[u32]` of `buf_bytes_len` bytes,
    // `bound_bytes <= buf_bytes_len`, and `u8` has alignment 1. The slice is
    // derived from `buf.as_ptr()` rather than dereferencing `ptr`.
    let buf_bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bound_bytes) };
    buf_bytes.get(offset..end)
}

/// Safely read `word_count` native-endian `u16` values from `ptr` after proving
/// the complete byte range lies within `buf[..valid_bytes]`. Does not require
/// 2-byte alignment of `ptr`.
fn read_u16_words_in_buffer(
    buf: &[u32],
    valid_bytes: usize,
    ptr: *const c_void,
    word_count: usize,
) -> Option<Vec<u16>> {
    let byte_len = word_count.checked_mul(std::mem::size_of::<u16>())?;
    let bytes = read_bytes_in_buffer(buf, valid_bytes, ptr, byte_len)?;
    Some(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&chunk| u16::from_ne_bytes(chunk))
            .collect(),
    )
}

fn decode_translation_prefixes(
    data: &[u32],
    valid_bytes: usize,
    ptr: *const c_void,
    byte_len: u32,
) -> Vec<String> {
    let byte_len = byte_len as usize;
    if byte_len < 4 || !byte_len.is_multiple_of(4) {
        return Vec::new();
    }
    let Some(words) = read_u16_words_in_buffer(data, valid_bytes, ptr, byte_len / 2) else {
        return Vec::new();
    };
    words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lang, codepage]| format!("{lang:04x}{codepage:04x}"))
        .collect()
}

fn decode_version_string(
    data: &[u32],
    valid_bytes: usize,
    ptr: *const c_void,
    char_len: u32,
) -> Option<String> {
    if char_len == 0 {
        return None;
    }
    let words = read_u16_words_in_buffer(data, valid_bytes, ptr, char_len as usize)?;
    let nul = words.iter().position(|&c| c == 0).unwrap_or(words.len());
    let value = String::from_utf16_lossy(&words[..nul]).trim().to_string();
    if value.is_empty() { None } else { Some(value) }
}

fn translation_prefixes(data: &[u32], valid_bytes: usize) -> Vec<String> {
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
    if ok {
        prefixes.extend(decode_translation_prefixes(data, valid_bytes, ptr, len));
    }
    for fallback in ["040904b0", "040904e4", "000004b0"] {
        if !prefixes.iter().any(|p| p.eq_ignore_ascii_case(fallback)) {
            prefixes.push(fallback.to_string());
        }
    }
    prefixes
}

fn query_first_string(
    data: &[u32],
    valid_bytes: usize,
    prefixes: &[String],
    key: &str,
) -> Option<String> {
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
        if ok && let Some(value) = decode_version_string(data, valid_bytes, ptr, len) {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack_bytes_into_u32_buffer(bytes: &[u8]) -> Vec<u32> {
        let mut buf = alloc_version_info_buffer(bytes.len());
        let dst = unsafe {
            std::slice::from_raw_parts_mut(
                buf.as_mut_ptr().cast::<u8>(),
                buf.len() * std::mem::size_of::<u32>(),
            )
        };
        dst[..bytes.len()].copy_from_slice(bytes);
        buf
    }

    #[test]
    fn reads_aligned_and_unaligned_utf16_words_safely() {
        let expected: [u16; 3] = [b'O' as u16, b'K' as u16, 0];

        // Aligned (offset 0) inside a DWORD-aligned buffer.
        let mut aligned_raw = Vec::new();
        for w in expected {
            aligned_raw.extend_from_slice(&w.to_ne_bytes());
        }
        let aligned_buf = pack_bytes_into_u32_buffer(&aligned_raw);
        let aligned_ptr = aligned_buf.as_ptr().cast::<c_void>();
        assert_eq!(aligned_ptr.addr() % std::mem::align_of::<u16>(), 0);
        assert_eq!(
            read_u16_words_in_buffer(&aligned_buf, aligned_raw.len(), aligned_ptr, expected.len()),
            Some(expected.to_vec())
        );

        // Unaligned (odd byte offset 1) inside a DWORD-aligned buffer.
        let mut unaligned_raw = vec![0xAAu8];
        for w in expected {
            unaligned_raw.extend_from_slice(&w.to_ne_bytes());
        }
        let unaligned_buf = pack_bytes_into_u32_buffer(&unaligned_raw);
        let unaligned_ptr = unaligned_buf
            .as_ptr()
            .cast::<u8>()
            .wrapping_add(1)
            .cast::<c_void>();
        assert_eq!(unaligned_ptr.addr() % std::mem::align_of::<u16>(), 1);
        assert_eq!(
            read_u16_words_in_buffer(
                &unaligned_buf,
                unaligned_raw.len(),
                unaligned_ptr,
                expected.len()
            ),
            Some(expected.to_vec())
        );
    }

    #[test]
    fn reads_utf16_at_allocation_start() {
        let words: [u16; 2] = [0x0409, 0x04b0];
        let mut raw = Vec::new();
        for w in words {
            raw.extend_from_slice(&w.to_ne_bytes());
        }
        let buf = pack_bytes_into_u32_buffer(&raw);
        let start_ptr = buf.as_ptr().cast::<c_void>();

        assert_eq!(
            read_u16_words_in_buffer(&buf, raw.len(), start_ptr, 0),
            Some(Vec::new())
        );
        assert_eq!(
            read_u16_words_in_buffer(&buf, raw.len(), start_ptr, 2),
            Some(words.to_vec())
        );
    }

    #[test]
    fn handles_pointer_at_allocation_end() {
        let words: [u16; 2] = [b'A' as u16, b'B' as u16];
        let mut raw = Vec::new();
        for w in words {
            raw.extend_from_slice(&w.to_ne_bytes());
        }
        let buf = pack_bytes_into_u32_buffer(&raw);
        let end_ptr = buf
            .as_ptr()
            .cast::<u8>()
            .wrapping_add(raw.len())
            .cast::<c_void>();

        // Zero-length read at exact end performs no memory access and returns empty.
        assert_eq!(
            read_u16_words_in_buffer(&buf, raw.len(), end_ptr, 0),
            Some(Vec::new())
        );
        // Any non-zero read at exact end is rejected.
        assert_eq!(read_u16_words_in_buffer(&buf, raw.len(), end_ptr, 1), None);

        // Last valid 2-byte word at `valid_bytes - 2` succeeds.
        let last_word_ptr = buf
            .as_ptr()
            .cast::<u8>()
            .wrapping_add(raw.len() - 2)
            .cast::<c_void>();
        assert_eq!(
            read_u16_words_in_buffer(&buf, raw.len(), last_word_ptr, 1),
            Some(vec![b'B' as u16])
        );
    }

    #[test]
    fn rejects_pointer_before_allocation() {
        let buf = alloc_version_info_buffer(8);
        let before_ptr = buf.as_ptr().cast::<u8>().wrapping_sub(1).cast::<c_void>();

        assert_eq!(read_u16_words_in_buffer(&buf, 8, before_ptr, 0), None);
        assert_eq!(read_u16_words_in_buffer(&buf, 8, before_ptr, 1), None);
    }

    #[test]
    fn rejects_pointer_beyond_allocation() {
        let buf = alloc_version_info_buffer(8);
        let beyond_valid = buf.as_ptr().cast::<u8>().wrapping_add(9).cast::<c_void>();
        let far_beyond = buf.as_ptr().cast::<u8>().wrapping_add(64).cast::<c_void>();

        assert_eq!(read_u16_words_in_buffer(&buf, 8, beyond_valid, 0), None);
        assert_eq!(read_u16_words_in_buffer(&buf, 8, beyond_valid, 1), None);
        assert_eq!(read_u16_words_in_buffer(&buf, 8, far_beyond, 0), None);
        assert_eq!(read_u16_words_in_buffer(&buf, 8, far_beyond, 1), None);
    }

    #[test]
    fn rejects_length_exceeding_available_bytes() {
        // 5 valid bytes rounds up to 2 u32 words (8 allocated bytes).
        let buf = alloc_version_info_buffer(5);
        let start_ptr = buf.as_ptr().cast::<c_void>();

        // 2 words (4 bytes) fits within valid_bytes (5).
        assert_eq!(
            read_u16_words_in_buffer(&buf, 5, start_ptr, 2),
            Some(vec![0u16, 0u16])
        );
        // 3 words (6 bytes) crosses valid_bytes (5) into Vec<u32> padding and must fail.
        assert_eq!(read_u16_words_in_buffer(&buf, 5, start_ptr, 3), None);
        // Crossing the entire allocation must also fail, even if valid_bytes is overstated.
        assert_eq!(read_u16_words_in_buffer(&buf, 1024, start_ptr, 5), None);
    }

    #[test]
    fn rejects_integer_overflow_scenarios() {
        let buf = alloc_version_info_buffer(8);
        let start_ptr = buf.as_ptr().cast::<c_void>();
        let offset_ptr = buf.as_ptr().cast::<u8>().wrapping_add(2).cast::<c_void>();

        // `word_count.checked_mul(2)` overflow.
        assert_eq!(
            read_u16_words_in_buffer(&buf, 8, start_ptr, usize::MAX),
            None
        );
        assert_eq!(
            read_u16_words_in_buffer(&buf, 8, start_ptr, (usize::MAX / 2) + 1),
            None
        );

        // `offset.checked_add(byte_len)` overflow where `word_count * 2` itself does not overflow.
        assert_eq!(
            read_u16_words_in_buffer(&buf, 8, offset_ptr, usize::MAX / 2),
            None
        );
        assert_eq!(
            read_bytes_in_buffer(&buf, 8, offset_ptr, usize::MAX - 1),
            None
        );
    }

    #[test]
    fn handles_empty_null_and_malformed_version_resources() {
        let empty: Vec<u32> = Vec::new();
        let buf = alloc_version_info_buffer(8);
        let start_ptr = buf.as_ptr().cast::<c_void>();

        // Null pointer rejected for both zero and non-zero counts.
        assert_eq!(read_u16_words_in_buffer(&buf, 8, std::ptr::null(), 0), None);
        assert_eq!(read_u16_words_in_buffer(&buf, 8, std::ptr::null(), 1), None);

        // Empty slice and zero valid_bytes reject any non-zero read.
        assert_eq!(
            read_u16_words_in_buffer(&empty, 0, empty.as_ptr().cast::<c_void>(), 1),
            None
        );
        assert_eq!(read_u16_words_in_buffer(&buf, 0, start_ptr, 1), None);

        // Malformed translation tables: < 4 bytes, non-multiple of 4, or out of bounds.
        assert!(decode_translation_prefixes(&buf, 8, start_ptr, 0).is_empty());
        assert!(decode_translation_prefixes(&buf, 8, start_ptr, 2).is_empty());
        assert!(decode_translation_prefixes(&buf, 8, start_ptr, 6).is_empty());
        assert!(decode_translation_prefixes(&buf, 8, start_ptr, 12).is_empty());
        assert!(decode_translation_prefixes(&buf, 8, std::ptr::null(), 4).is_empty());

        // Valid translation table decodes correctly.
        let mut trans_raw = Vec::new();
        for w in [0x0409u16, 0x04b0u16] {
            trans_raw.extend_from_slice(&w.to_ne_bytes());
        }
        let trans_buf = pack_bytes_into_u32_buffer(&trans_raw);
        assert_eq!(
            decode_translation_prefixes(
                &trans_buf,
                trans_raw.len(),
                trans_buf.as_ptr().cast::<c_void>(),
                4
            ),
            vec!["040904b0".to_string()]
        );

        // Malformed/empty version strings: zero length, out-of-bounds, whitespace-only.
        assert_eq!(decode_version_string(&buf, 8, start_ptr, 0), None);
        assert_eq!(decode_version_string(&buf, 8, start_ptr, 100), None);
        assert_eq!(decode_version_string(&buf, 8, std::ptr::null(), 2), None);

        let mut ws_raw = Vec::new();
        for w in [b' ' as u16, b'\t' as u16, 0u16] {
            ws_raw.extend_from_slice(&w.to_ne_bytes());
        }
        let ws_buf = pack_bytes_into_u32_buffer(&ws_raw);
        assert_eq!(
            decode_version_string(&ws_buf, ws_raw.len(), ws_buf.as_ptr().cast::<c_void>(), 3),
            None
        );

        // Valid version string with NUL terminator and surrounding whitespace.
        let mut str_raw = Vec::new();
        for w in [b' ' as u16, b'V' as u16, b'1' as u16, 0u16, b'X' as u16] {
            str_raw.extend_from_slice(&w.to_ne_bytes());
        }
        let str_buf = pack_bytes_into_u32_buffer(&str_raw);
        assert_eq!(
            decode_version_string(
                &str_buf,
                str_raw.len(),
                str_buf.as_ptr().cast::<c_void>(),
                5
            ),
            Some("V1".to_string())
        );
    }

    #[test]
    fn version_info_buffer_is_dword_aligned() {
        let buf = alloc_version_info_buffer(17);
        assert_eq!(buf.as_ptr().addr() % std::mem::align_of::<u32>(), 0);
        assert!(buf.len() * std::mem::size_of::<u32>() >= 17);
    }
}
