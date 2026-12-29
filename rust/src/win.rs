//! Small helpers around Windows: registry, folders, message boxes, starting other programs, time.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, PCWSTR, w};

/// Text up to the first zero
pub fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

// ---------------------------------------------------------------- Registry (only the part of the current user)

pub struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { _ = RegCloseKey(self.0) };
    }
}
impl Key {
    pub fn open(path: &str) -> Option<Key> {
        let mut k = HKEY::default();
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut k) }.ok().ok()?;
        Some(Key(k))
    }
    pub fn create(path: &str) -> Result<Key, String> {
        let mut k = HKEY::default();
        unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut k, None) }.ok().map_err(|e| e.message())?;
        Ok(Key(k))
    }
    pub fn string(&self, name: &str) -> Option<String> {
        let (mut b, mut n) = ([0u16; 1024], 2048u32);
        unsafe { RegGetValueW(self.0, None, &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)) }.ok().ok()?;
        Some(text(&b))
    }
    pub fn number(&self, name: &str) -> Option<u32> {
        let (mut v, mut n) = (0u32, 4u32);
        unsafe { RegGetValueW(self.0, None, &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.ok().ok()?;
        Some(v)
    }
    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let b: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        unsafe { RegSetValueExW(self.0, &HSTRING::from(name), None, REG_SZ, Some(&b)) }.ok().map_err(|e| e.message())
    }
    pub fn remove(&self, name: &str) {
        unsafe { _ = RegDeleteValueW(self.0, &HSTRING::from(name)) };
    }
}

// ---------------------------------------------------------------- Folders and programs

pub fn folder(id: &GUID) -> PathBuf {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) else { return PathBuf::new() };
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        PathBuf::from(s)
    }
}
pub fn windows_dir() -> PathBuf {
    folder(&FOLDERID_Windows)
}

/// Opens an address or a file with the program Windows uses for it.
pub fn open(target: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL) };
}
/// Shows a folder, or a file selected in its folder.
pub fn explore(path: &Path, select: bool) {
    // Full path, so that no program of the same name from another folder starts
    let exe = windows_dir().join("explorer.exe");
    let args = if select { format!("/select,\"{}\"", path.display()) } else { format!("\"{}\"", path.display()) };
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(exe.as_os_str()), &HSTRING::from(args), None, SW_SHOWNORMAL) };
}

pub fn message(owner: Option<HWND>, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(owner, &HSTRING::from(text), w!("AsciiLive"), style) }
}

/// Moves a folder to the recycle bin.
pub fn recycle(path: &Path) -> Result<(), String> {
    let from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16, ..Default::default() };
    match unsafe { SHFileOperationW(&mut op) } {
        0 if !op.fAnyOperationsAborted.as_bool() => Ok(()),
        0 => Err("aborted".into()),
        n => Err(std::io::Error::from_raw_os_error(n).to_string()),
    }
}

// ---------------------------------------------------------------- Time

#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// Hours since midnight with their fraction
    pub hours: f64,
    /// 1 on the first of January
    pub day_of_year: u32,
    pub milli: u32,
}
pub fn now() -> Now {
    let t = unsafe { GetLocalTime() };
    let (y, m, d) = (t.wYear as i32, t.wMonth as u32, t.wDay as u32);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][(m as usize - 1).min(11)] + (leap && m > 2) as u32;
    Now { year: y, month: m, day: d, hours: t.wHour as f64 + t.wMinute as f64 / 60.0 + t.wSecond as f64 / 3600.0, day_of_year: before + d, milli: t.wMilliseconds as u32 }
}
/// Hours that local time is ahead of UTC, daylight saving time included
pub fn utc_offset() -> f64 {
    use windows::Win32::System::Time::*;
    let mut z = TIME_ZONE_INFORMATION::default();
    let bias = match unsafe { GetTimeZoneInformation(&mut z) } {
        2 => z.Bias + z.DaylightBias,
        1 => z.Bias + z.StandardBias,
        _ => z.Bias,
    };
    -bias as f64 / 60.0
}
/// `2026-12-29 18:30:05`
pub fn stamp() -> String {
    let n = now();
    let s = (n.hours * 3600.0).round() as u32;
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", n.year, n.month, n.day, s / 3600, s / 60 % 60, s % 60)
}

/// Accent colour of Windows as `#rrggbb`
pub fn accent() -> String {
    // Stored as 0xAABBGGRR
    match Key::open("Software\\Microsoft\\Windows\\DWM").and_then(|k| k.number("AccentColor")) {
        Some(v) => format!("#{:02x}{:02x}{:02x}", v & 255, v >> 8 & 255, v >> 16 & 255),
        None => "#0078d4".into(),
    }
}
/// Do programs use dark colours?
pub fn dark_mode() -> bool {
    Key::open("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").and_then(|k| k.number("AppsUseLightTheme")) != Some(1)
}
