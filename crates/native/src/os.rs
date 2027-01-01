//! OS integration helpers (settings directory, theme, reduced motion, local time, clipboard).

use std::path::PathBuf;

use processlens_core::TimestampMs;

use crate::persistence::SETTINGS_FILE_NAME;

const APP_CONFIG_DIR_NAME: &str = "app.processlens.desktop";
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DateTimeParts {
    year: i32,
    month: u8, // 1..=12
    day: u8,   // 1..=31
    hour: u8,  // 0..=23
    minute: u8,
    second: u8,
}

/// Resolves the persistent `settings.json` path for ProcessLens.
///
/// Matches the v0.1.2 identifier (`app.processlens.desktop`) under `%APPDATA%` on Windows.
pub fn resolve_settings_path() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(roaming) = windows_impl::roaming_appdata_dir() {
            return roaming.join(APP_CONFIG_DIR_NAME).join(SETTINGS_FILE_NAME);
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata)
                .join(APP_CONFIG_DIR_NAME)
                .join(SETTINGS_FILE_NAME);
        }
        std::env::temp_dir()
            .join(APP_CONFIG_DIR_NAME)
            .join(SETTINGS_FILE_NAME)
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return PathBuf::from(xdg)
                .join(APP_CONFIG_DIR_NAME)
                .join(SETTINGS_FILE_NAME);
        }
        if let Some(home) = std::env::var_os("HOME")
            && !home.is_empty()
        {
            return PathBuf::from(home)
                .join(".config")
                .join(APP_CONFIG_DIR_NAME)
                .join(SETTINGS_FILE_NAME);
        }
        std::env::temp_dir()
            .join(APP_CONFIG_DIR_NAME)
            .join(SETTINGS_FILE_NAME)
    }
}

/// Returns the primary monitor's logical work area `(width, height)` in device-independent px.
///
/// Accounts for taskbar reservation and system DPI scaling on Windows.
pub fn primary_work_area_logical() -> Option<(f32, f32)> {
    #[cfg(windows)]
    {
        windows_impl::primary_work_area_logical()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Detects whether the OS prefers dark mode for apps.
pub fn detect_system_dark_mode() -> bool {
    #[cfg(windows)]
    {
        windows_impl::detect_system_dark_mode()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Detects whether the OS prefers reduced motion / disabled client-area animations.
pub fn detect_os_reduced_motion() -> bool {
    #[cfg(windows)]
    {
        windows_impl::detect_os_reduced_motion()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Formats a Unix epoch timestamp in milliseconds as local `HH:MM:SS` (24-hour).
pub fn format_time_local(ms: Option<TimestampMs>) -> String {
    let Some(parts) = ms.and_then(unix_ms_to_local_parts) else {
        return "—".to_string();
    };
    format!("{:02}:{:02}:{:02}", parts.hour, parts.minute, parts.second)
}

/// Formats a process start timestamp in local time: `HH:MM` if today, else `Mon D`.
pub fn format_start_time_local(ms: Option<TimestampMs>) -> String {
    let Some(parts) = ms.and_then(unix_ms_to_local_parts) else {
        return "—".to_string();
    };
    let now = current_local_parts();
    if (parts.year, parts.month, parts.day) == (now.year, now.month, now.day) {
        format!("{:02}:{:02}", parts.hour, parts.minute)
    } else {
        format!("{} {}", month_label(parts.month), parts.day)
    }
}

/// Formats a Unix epoch timestamp in milliseconds as local `Mon D HH:MM:SS`.
pub fn format_date_time_local(ms: Option<TimestampMs>) -> String {
    let Some(parts) = ms.and_then(unix_ms_to_local_parts) else {
        return "—".to_string();
    };
    format!(
        "{} {} {:02}:{:02}:{:02}",
        month_label(parts.month),
        parts.day,
        parts.hour,
        parts.minute,
        parts.second
    )
}

fn month_label(month: u8) -> &'static str {
    MONTHS
        .get(usize::from(month.saturating_sub(1)))
        .copied()
        .unwrap_or("Jan")
}

fn unix_ms_to_local_parts(ms: TimestampMs) -> Option<DateTimeParts> {
    #[cfg(windows)]
    {
        windows_impl::unix_ms_to_local_parts(ms)
    }
    #[cfg(not(windows))]
    {
        Some(unix_ms_to_utc_parts(ms))
    }
}

fn current_local_parts() -> DateTimeParts {
    #[cfg(windows)]
    {
        windows_impl::current_local_parts()
    }
    #[cfg(not(windows))]
    {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        unix_ms_to_utc_parts(ms)
    }
}

/// Howard Hinnant's civil-from-days algorithm (UTC fallback for non-Windows builds).
#[cfg(not(windows))]
fn unix_ms_to_utc_parts(ms: TimestampMs) -> DateTimeParts {
    let total_secs = ms.div_euclid(1_000);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let z = total_secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = (yoe as i64 + era * 400) as i32;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    if month <= 2 {
        year += 1;
    }
    let hour = (secs_of_day / 3_600) as u8;
    let minute = ((secs_of_day % 3_600) / 60) as u8;
    let second = (secs_of_day % 60) as u8;
    DateTimeParts {
        year,
        month,
        day,
        hour,
        minute,
        second,
    }
}

/// Abstraction over writing plain text to the system clipboard.
pub trait ClipboardWriter {
    fn write_text(&mut self, text: &str) -> Result<(), String>;
}

/// System clipboard writer backed by `arboard`.
#[derive(Default)]
pub struct SystemClipboard;

impl ClipboardWriter for SystemClipboard {
    fn write_text(&mut self, text: &str) -> Result<(), String> {
        let mut clipboard = arboard::Clipboard::new().map_err(|err| err.to_string())?;
        clipboard
            .set_text(text.to_owned())
            .map_err(|err| err.to_string())
    }
}

/// Writes `value` via `writer` and returns `(succeeded, announcement)`.
pub fn copy_with_feedback(
    writer: &mut dyn ClipboardWriter,
    label: &str,
    value: &str,
) -> (bool, String) {
    match writer.write_text(value) {
        Ok(()) => (true, format!("{label} copied.")),
        Err(_) => (false, format!("Could not copy {label}.")),
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::path::PathBuf;

    use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME, RECT, SYSTEMTIME};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::Shell::{
        FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        SystemParametersInfoW,
    };
    use windows::core::w;

    use super::DateTimeParts;

    /// 100-nanosecond intervals between 1601-01-01 and 1970-01-01.
    const UNIX_EPOCH_IN_FILETIME_TICKS: i128 = 116_444_736_000_000_000;

    pub(super) fn roaming_appdata_dir() -> Option<PathBuf> {
        let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, None) }
            .ok()?;
        let path = unsafe { raw.to_string() }.ok().map(PathBuf::from);
        unsafe { CoTaskMemFree(Some(raw.0.cast())) };
        path
    }

    pub(super) fn primary_work_area_logical() -> Option<(f32, f32)> {
        let mut rect = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&mut rect as *mut RECT).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if ok.is_err() {
            return None;
        }
        let dpi = unsafe { GetDpiForSystem() };
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        let w = (rect.right - rect.left) as f32 / scale;
        let h = (rect.bottom - rect.top) as f32 / scale;
        (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
    }

    pub(super) fn detect_system_dark_mode() -> bool {
        let mut value: u32 = 0;
        let mut size = size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        if status == ERROR_SUCCESS {
            value == 0
        } else {
            true
        }
    }

    pub(super) fn detect_os_reduced_motion() -> bool {
        let mut animations_enabled: i32 = 1;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&mut animations_enabled as *mut i32).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if ok.is_ok() {
            animations_enabled == 0
        } else {
            false
        }
    }

    pub(super) fn unix_ms_to_local_parts(ms: i64) -> Option<DateTimeParts> {
        let ticks = i128::from(ms)
            .checked_mul(10_000)?
            .checked_add(UNIX_EPOCH_IN_FILETIME_TICKS)?;
        if ticks < 0 || ticks > i128::from(u64::MAX) {
            return None;
        }
        let ticks_u64 = ticks as u64;
        let ft = FILETIME {
            dwLowDateTime: ticks_u64 as u32,
            dwHighDateTime: (ticks_u64 >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        unsafe {
            FileTimeToSystemTime(&ft, &mut utc).ok()?;
            SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        }
        Some(systemtime_to_parts(local))
    }

    pub(super) fn current_local_parts() -> DateTimeParts {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        unix_ms_to_local_parts(now_ms).unwrap_or(DateTimeParts {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        })
    }

    fn systemtime_to_parts(st: SYSTEMTIME) -> DateTimeParts {
        DateTimeParts {
            year: i32::from(st.wYear),
            month: st.wMonth as u8,
            day: st.wDay as u8,
            hour: st.wHour as u8,
            minute: st.wMinute as u8,
            second: st.wSecond as u8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockClipboard {
        fail: bool,
        last_written: Option<String>,
    }

    impl ClipboardWriter for MockClipboard {
        fn write_text(&mut self, text: &str) -> Result<(), String> {
            if self.fail {
                Err("clipboard busy".to_string())
            } else {
                self.last_written = Some(text.to_string());
                Ok(())
            }
        }
    }

    #[test]
    fn clipboard_error_propagates_to_announcement() {
        let mut failing = MockClipboard {
            fail: true,
            last_written: None,
        };
        assert_eq!(
            copy_with_feedback(&mut failing, "Image path", "C:\\Windows\\notepad.exe"),
            (false, "Could not copy Image path.".to_string())
        );
        assert!(failing.last_written.is_none());

        let mut succeeding = MockClipboard {
            fail: false,
            last_written: None,
        };
        assert_eq!(
            copy_with_feedback(&mut succeeding, "Image path", "C:\\Windows\\notepad.exe"),
            (true, "Image path copied.".to_string())
        );
        assert_eq!(
            succeeding.last_written.as_deref(),
            Some("C:\\Windows\\notepad.exe")
        );
    }

    #[test]
    fn local_time_formatting_handles_none_and_shapes() {
        assert_eq!(format_time_local(None), "—");
        assert_eq!(format_start_time_local(None), "—");
        assert_eq!(format_date_time_local(None), "—");

        let t = format_time_local(Some(1_700_000_000_000));
        assert_eq!(t.len(), 8);
        assert_eq!(&t[2..3], ":");
        assert_eq!(&t[5..6], ":");

        let dt = format_date_time_local(Some(1_700_000_000_000));
        assert!(
            dt.ends_with(&t),
            "expected date-time '{dt}' to end with '{t}'"
        );

        // Timestamp well in the past should format as "Mon D"
        let old = format_start_time_local(Some(1_600_000_000_000));
        assert!(old.contains(' '), "expected 'Mon D', got '{old}'");

        // Current timestamp should format as "HH:MM"
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let today = format_start_time_local(Some(now_ms));
        assert_eq!(today.len(), 5, "expected 'HH:MM', got '{today}'");
        assert_eq!(&today[2..3], ":");
    }
}
