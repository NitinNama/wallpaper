//! Settings of Windows that AsciiLive touches: start with Windows, lock screen, place, screen on or off, old names.

use crate::{app, image, loc, settings, win};
use std::path::{Path, PathBuf};
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Foundation::TimeSpan;
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

// A test copy (`--data`) never changes Windows, otherwise it would take the place of the installed program.

pub fn autostart() -> bool {
    !settings::own_data_dir() && win::Key::open(RUN).is_some_and(|k| k.string("AsciiLive").is_some())
}
pub fn set_autostart(on: bool) -> Result<(), String> {
    if settings::own_data_dir() {
        return Err("not in a test copy".into());
    }
    let k = win::Key::create(RUN)?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        k.set("AsciiLive", &format!("\"{}\" --tray", exe.display()))
    } else {
        k.remove("AsciiLive");
        Ok(())
    }
}

/// Settings and wallpapers from the time when the program was called AsciiWall
pub fn migrate() {
    for root in [FOLDERID_RoamingAppData, FOLDERID_Documents] {
        let root = win::folder(&root);
        let (old, new) = (root.join("AsciiWall"), root.join("AsciiLive"));
        if old.is_dir() && !new.exists() {
            _ = std::fs::rename(old, new);
        }
    }
    if let Some(k) = win::Key::open(RUN).filter(|k| k.string("AsciiWall").is_some()) {
        drop(k);
        if let Ok(k) = win::Key::create(RUN) {
            k.remove("AsciiWall");
        }
        _ = set_autostart(true);
    }
}

pub fn clip_dir() -> PathBuf {
    win::folder(&FOLDERID_Videos).join("AsciiLive")
}

// ---------------------------------------------------------------- Screen

/// Asks for news when the screen goes off, nobody sees a wallpaper then.
pub fn watch_display(h: HWND) {
    unsafe { _ = RegisterPowerSettingNotification(HANDLE(h.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE) };
}
/// Is the screen off, according to a WM_POWERBROADCAST message?
pub fn display_state(wp: WPARAM, lp: LPARAM) -> Option<bool> {
    if wp.0 as u32 != PBT_POWERSETTINGCHANGE || lp.0 == 0 {
        return None;
    }
    let s = unsafe { &*(lp.0 as *const POWERBROADCAST_SETTING) };
    (s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE).then_some(s.Data[0] == 0)
}

// ---------------------------------------------------------------- Lock screen

/// Saves the picture and uses it for the lock screen. Windows remembers pictures by their path, so each one has a new name.
pub fn set_lock_screen((w, h, rgba): (u32, u32, Vec<u8>)) -> Result<(), String> {
    let e = |e: windows::core::Error| e.message();
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
    let dir = settings::data_dir().join("lockscreen");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let n = win::now();
    let s = (n.hours * 3600.0).round() as u32;
    let path = dir.join(format!("lock-{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}.png", n.year, n.month, n.day, s / 3600, s / 60 % 60, s % 60, n.milli));
    image::save(&path, w, h, &rgba, None).map_err(e)?;
    if settings::own_data_dir() {
        return Ok(());
    }
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str())).and_then(|f| f.join()).map_err(e)?;
    LockScreen::SetImageFileAsync(&file).and_then(|a| a.join()).map_err(e)?;
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let ours = old.file_name().is_some_and(|n| n.to_string_lossy().starts_with("lock-")) && old.extension().is_some_and(|e| e == "png");
        if ours && old != path {
            _ = std::fs::remove_file(old);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- Place

/// Rough place from Windows, rounded to about 10 km. That is enough for the weather and the sun. The error is a text of the app.
pub fn locate() -> Result<(f64, f64), &'static str> {
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
    let ask = || -> windows::core::Result<Option<(f64, f64)>> {
        if Geolocator::RequestAccessAsync()?.join()? != GeolocationAccessStatus::Allowed {
            return Ok(None);
        }
        let g = Geolocator::new()?;
        g.SetDesiredAccuracyInMeters(&windows::Foundation::PropertyValue::CreateUInt32(5000)?.cast::<windows::Foundation::IReference<u32>>()?)?;
        let hours = |h: i64| TimeSpan { Duration: h * 36_000_000_000 };
        let p = g.GetGeopositionAsyncWithAgeAndTimeout(hours(6), TimeSpan { Duration: 200_000_000 })?.join()?.Coordinate()?.Point()?.Position()?;
        Ok(Some((p.Latitude, p.Longitude)))
    };
    use windows::core::Interface;
    match ask() {
        Ok(Some((a, b))) => Ok(((a * 10.0).round() / 10.0, (b * 10.0).round() / 10.0)),
        Ok(None) => Err("locationDenied"),
        Err(e) if e.code() == E_ACCESSDENIED => Err("locationDenied"),
        Err(e) => {
            crate::log(&format!("location: {}", e.message()));
            Err("locationFailed")
        }
    }
}

// ---------------------------------------------------------------- Dialogs

/// Lets the user pick files. Must run in a `free` task.
pub fn pick_files(title: &str, kind: &str, patterns: &str) -> Vec<PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    let run = || -> windows::core::Result<Vec<PathBuf>> {
        unsafe {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let (kind, patterns, every) = (HSTRING::from(kind), HSTRING::from(patterns), HSTRING::from(loc::get("allFiles")));
            let any = HSTRING::from("*.*");
            let filter = |n: &HSTRING, p: &HSTRING| COMDLG_FILTERSPEC { pszName: windows::core::PCWSTR(n.as_ptr()), pszSpec: windows::core::PCWSTR(p.as_ptr()) };
            d.SetFileTypes(&[filter(&kind, &patterns), filter(&every, &any)])?;
            d.SetTitle(&HSTRING::from(title))?;
            d.SetOptions(d.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
            d.Show(owner())?;
            let list = d.GetResults()?;
            (0..list.GetCount()?).map(|i| path_of(&list.GetItemAt(i)?)).collect()
        }
    };
    run().unwrap_or_default()
}

/// Asks where to save a file. Must run in a `free` task.
pub fn pick_target(title: &str, kind: &str, ext: &str, name: &str, dir: Option<&Path>) -> Option<PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    let run = || -> windows::core::Result<PathBuf> {
        unsafe {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            let (kind, pattern) = (HSTRING::from(format!("{kind} (*.{ext})")), HSTRING::from(format!("*.{ext}")));
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: windows::core::PCWSTR(kind.as_ptr()), pszSpec: windows::core::PCWSTR(pattern.as_ptr()) }])?;
            d.SetTitle(&HSTRING::from(title))?;
            d.SetDefaultExtension(&HSTRING::from(ext))?;
            // Characters that must not be part of a file name
            let name: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
            d.SetFileName(&HSTRING::from(name))?;
            if let Some(dir) = dir {
                d.SetFolder(&SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None)?)?;
            }
            d.Show(owner())?;
            path_of(&d.GetResult()?)
        }
    };
    run().ok()
}
unsafe fn path_of(i: &IShellItem) -> windows::core::Result<PathBuf> {
    unsafe {
        let p = i.GetDisplayName(SIGDN_FILESYSPATH)?;
        let s = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        Ok(s.into())
    }
}
/// Dialogs belong to the gallery if it is open
pub fn owner() -> Option<HWND> {
    app::with(|a| a.gallery.as_ref().map(|g| g.hwnd)).flatten()
}
