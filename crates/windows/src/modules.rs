//! On-demand loaded module enumeration.
//!
//! Uses `EnumProcessModulesEx(LIST_MODULES_ALL)` with `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`
//! (closed immediately), falling back to Tool Help (`TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32`)
//! with bounded `ERROR_BAD_LENGTH` retries.

use crate::error::{map_win32_error, now_unix_ms, win32_code};
use crate::handle::{OwnedHandle, open_process_for_modules};
use processlens_core::{Field, ModuleEntry, ModuleList, UnavailableReason};
use std::collections::HashSet;
use windows::Win32::Foundation::{ERROR_BAD_LENGTH, HMODULE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
    TH32CS_SNAPMODULE32,
};
use windows::Win32::System::ProcessStatus::{
    EnumProcessModulesEx, GetModuleFileNameExW, GetModuleInformation, LIST_MODULES_ALL, MODULEINFO,
};

const MAX_MODULES: usize = 8_192;
const MAX_RETRIES: usize = 4;
const MAX_PATH_CHARS: usize = 32_768;

/// Collect loaded modules for `pid`, deduplicated case-insensitively by full
/// path and sorted alphabetically by module name.
pub fn collect_modules(pid: u32) -> Field<ModuleList> {
    let checked_at_ms = now_unix_ms();

    match collect_via_psapi(pid) {
        Ok(items) => Field::Available(ModuleList {
            items: dedupe_and_sort(items),
            checked_at_ms,
            source: "EnumProcessModulesEx (LIST_MODULES_ALL)".into(),
        }),
        Err(psapi_err) => {
            if psapi_err == UnavailableReason::ProcessExited {
                return Field::Unavailable(psapi_err);
            }
            match collect_via_toolhelp(pid) {
                Ok(items) => Field::Available(ModuleList {
                    items: dedupe_and_sort(items),
                    checked_at_ms,
                    source: "CreateToolhelp32Snapshot (TH32CS_SNAPMODULE)".into(),
                }),
                Err(_) => Field::Unavailable(psapi_err),
            }
        }
    }
}

fn collect_via_psapi(pid: u32) -> Result<Vec<ModuleEntry>, UnavailableReason> {
    let handle = open_process_for_modules(pid)?;
    let mut modules: Vec<HMODULE> = vec![HMODULE::default(); 256];
    let mut count: usize = 0;

    for _ in 0..MAX_RETRIES {
        let cb = (modules.len() * std::mem::size_of::<HMODULE>()) as u32;
        let mut needed: u32 = 0;
        unsafe {
            EnumProcessModulesEx(
                handle.raw(),
                modules.as_mut_ptr(),
                cb,
                &mut needed,
                LIST_MODULES_ALL,
            )
        }
        .map_err(|err| map_win32_error(win32_code(&err)))?;

        let total_needed = (needed as usize) / std::mem::size_of::<HMODULE>();
        if total_needed <= modules.len() {
            count = total_needed;
            break;
        }
        if total_needed > MAX_MODULES {
            count = modules.len();
            break;
        }
        modules.resize(total_needed, HMODULE::default());
        count = total_needed;
    }

    let mut path_buf = vec![0u16; 1024];
    let mut entries = Vec::with_capacity(count);

    for &hmod in &modules[..count] {
        if hmod.is_invalid() || hmod.0.is_null() {
            continue;
        }
        let path = read_module_path(&handle, hmod, &mut path_buf);
        let name = basename(&path);

        let mut info = MODULEINFO::default();
        let (base_address, size_bytes) = if unsafe {
            GetModuleInformation(
                handle.raw(),
                hmod,
                &mut info,
                std::mem::size_of::<MODULEINFO>() as u32,
            )
        }
        .is_ok()
        {
            (info.lpBaseOfDll as u64, info.SizeOfImage)
        } else {
            (hmod.0 as u64, 0)
        };

        entries.push(ModuleEntry {
            name,
            path,
            base_address,
            size_bytes,
            company_name: None,
        });
    }

    drop(handle);
    Ok(entries)
}

fn read_module_path(handle: &OwnedHandle, hmod: HMODULE, buf: &mut Vec<u16>) -> String {
    loop {
        let len =
            unsafe { GetModuleFileNameExW(Some(handle.raw()), Some(hmod), buf.as_mut_slice()) }
                as usize;
        if len == 0 {
            return String::new();
        }
        if len < buf.len() || buf.len() >= MAX_PATH_CHARS {
            return String::from_utf16_lossy(&buf[..len.min(buf.len())]);
        }
        let next_len = (buf.len() * 2).min(MAX_PATH_CHARS);
        buf.resize(next_len, 0);
    }
}

fn collect_via_toolhelp(pid: u32) -> Result<Vec<ModuleEntry>, UnavailableReason> {
    let flags = TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32;
    let mut last_err = UnavailableReason::AccessDenied;

    for _ in 0..MAX_RETRIES {
        match unsafe { CreateToolhelp32Snapshot(flags, pid) } {
            Ok(raw) => {
                let snapshot = OwnedHandle::new(raw);
                let mut entry = MODULEENTRY32W {
                    dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
                    ..Default::default()
                };
                let mut entries = Vec::new();
                let mut ok = unsafe { Module32FirstW(snapshot.raw(), &mut entry) }.is_ok();
                while ok {
                    let name = utf16_z(&entry.szModule);
                    let path = utf16_z(&entry.szExePath);
                    entries.push(ModuleEntry {
                        name: if name.is_empty() {
                            basename(&path)
                        } else {
                            name
                        },
                        path,
                        base_address: entry.modBaseAddr as u64,
                        size_bytes: entry.modBaseSize,
                        company_name: None,
                    });
                    ok = unsafe { Module32NextW(snapshot.raw(), &mut entry) }.is_ok();
                }
                return Ok(entries);
            }
            Err(err) => {
                let code = win32_code(&err);
                if code == ERROR_BAD_LENGTH.0 {
                    last_err = map_win32_error(code);
                    continue;
                }
                return Err(map_win32_error(code));
            }
        }
    }

    Err(last_err)
}

fn utf16_z(raw: &[u16]) -> String {
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..len])
}

fn basename(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn dedupe_and_sort(items: Vec<ModuleEntry>) -> Vec<ModuleEntry> {
    let mut seen: HashSet<String> = HashSet::with_capacity(items.len());
    let mut out: Vec<ModuleEntry> = Vec::with_capacity(items.len());
    for item in items {
        let key = if item.path.is_empty() {
            format!("base:{}", item.base_address)
        } else {
            item.path.to_ascii_lowercase()
        };
        if seen.insert(key) {
            out.push(item);
        }
    }
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| {
                a.path
                    .to_ascii_lowercase()
                    .cmp(&b.path.to_ascii_lowercase())
            })
    });
    out
}
