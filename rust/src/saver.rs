//! Wallpapers as a screen saver of Windows. A screen saver is a program with the ending .scr that is started with `/s`: this is
//! AsciiLive itself, as a hard link next to the program that needs no space. It is only registered for the current user.

use crate::desktop::{self, Rect};
use crate::library::{self, Library, Source, UrlOptions, Wallpaper};
use crate::page::{self, Network};
use crate::settings::{self, Settings};
use crate::{loc, win};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetStockObject, HBRUSH, BLACK_BRUSH};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

const DESKTOP: &str = "Control Panel\\Desktop";

fn link() -> PathBuf {
    crate::exe_dir().join("AsciiLive.scr")
}
pub fn enabled() -> bool {
    win::Key::open(DESKTOP).and_then(|k| k.string("SCRNSAVE.EXE")).is_some_and(|s| s.to_lowercase().ends_with("\\asciilive.scr"))
}
pub fn minutes() -> u32 {
    let s: u32 = win::Key::open(DESKTOP).and_then(|k| k.string("ScreenSaveTimeOut")?.parse().ok()).unwrap_or(0);
    if s > 0 { (s / 60).max(1) } else { 10 }
}

pub fn set(on: bool, minutes: u32) -> Result<(), String> {
    if settings::own_data_dir() {
        return Err("not in a test copy".into());
    }
    let was = enabled();
    let k = win::Key::create(DESKTOP)?;
    let tell = |action, value| unsafe { _ = SystemParametersInfoW(action, value, None, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
    if on {
        renew()?;
        k.set("SCRNSAVE.EXE", &link().to_string_lossy())?;
        tell(SPI_SETSCREENSAVETIMEOUT, minutes.clamp(1, 600) * 60);
        tell(SPI_SETSCREENSAVEACTIVE, 1);
    } else if was {
        k.remove("SCRNSAVE.EXE");
        tell(SPI_SETSCREENSAVEACTIVE, 0);
    }
    Ok(())
}

/// After an update the link still shows the old program.
pub fn refresh() {
    if enabled() && !settings::own_data_dir() {
        let r = renew().and_then(|_| win::Key::create(DESKTOP)?.set("SCRNSAVE.EXE", &link().to_string_lossy()));
        if let Err(e) = r {
            crate::log(&format!("screen saver: {e}"));
        }
    }
}
fn renew() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        _ = std::fs::remove_file(link());
        std::fs::hard_link(&exe, link()).or_else(|_| std::fs::copy(&exe, link()).map(drop)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Shows it now, the same way Windows does
pub fn test() {
    if let Ok(exe) = std::env::current_exe() {
        _ = std::process::Command::new(exe).arg("/s").spawn();
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => unsafe {
            SetCursor(None);
            LRESULT(1)
        },
        WM_CLOSE => {
            STOP.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

pub fn show() {
    unsafe {
        // Windows may start it twice
        let Ok(_mutex) = CreateMutexW(None, true, w!("AsciiLive.ScreenSaver")) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let (settings, _) = Settings::load();
        loc::set(&settings.language);
        let mut library = Library::default();
        library.scan();
        if library.items.is_empty() {
            return;
        }
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: crate::app::instance(), lpszClassName: w!("AsciiLive.Saver"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
        RegisterClassW(&class);
        let monitors = desktop::monitors();
        let areas: Vec<(Rect, String)> = if settings.span {
            vec![(desktop::whole_desktop(), monitors.iter().find(|m| m.primary).map(|m| m.name.clone()).unwrap_or_default())]
        } else {
            monitors.iter().map(|m| (m.area, m.name.clone())).collect()
        };
        let theme = if settings.color_theme == "accent" { win::accent() } else { settings.color_theme.clone() };
        let mut threads = Vec::new();
        for (a, monitor) in areas {
            let w = pick(&settings, &library, &monitor);
            let url = w.build_url(&settings.values(&w.id), &UrlOptions { fps: settings.fps(), lang: loc::lang(), theme: &theme, ..Default::default() });
            let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("AsciiLive.Saver"), &HSTRING::from("AsciiLive"), WS_POPUP | WS_VISIBLE, a.x, a.y, a.w, a.h, None, None, Some(crate::app::instance()), None) else { continue };
            _ = SetForegroundWindow(h);
            let (h, dir, foreign, builtin) = (h.0 as isize, w.folder.clone(), w.source == Source::Community, w.source == Source::Builtin);
            threads.push(std::thread::spawn(move || {
                let o = page::Options {
                    dir,
                    shared: library::builtin_dir().join("_shared"),
                    url,
                    lang: loc::lang().into(),
                    w: a.w,
                    h: a.h,
                    dpr: 1.0,
                    storage: None,
                    out: page::Out::Window(HWND(h as _)),
                    simulated: false,
                    interpreter: foreign,
                    network: if builtin { Network::Weather } else { Network::None },
                    before: String::new(),
                };
                if let Err(e) = page::open(o) {
                    return crate::log(&format!("screen saver: {e}"));
                }
                while !STOP.load(Ordering::Relaxed) {
                    let wait = page::pump().min(100.0);
                    std::thread::sleep(Duration::from_secs_f64(wait / 1000.0));
                }
                page::close();
            }));
        }
        SetCursor(None);

        // Ends with a key, a click or a clear movement of the mouse. A little shaking does not count.
        let place = || {
            let mut p = POINT::default();
            _ = GetCursorPos(&mut p);
            p
        };
        let pressed = || (1..255).fold(false, |on, k| GetAsyncKeyState(k) as u16 & 0x8001 != 0 || on);
        let (begun, mut start) = (Instant::now(), place());
        while !STOP.load(Ordering::Relaxed) {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            let (now, key) = (place(), pressed());
            if begun.elapsed() < Duration::from_millis(700) {
                start = now; // keys that were already down
            } else if key || (now.x - start.x).abs() + (now.y - start.y).abs() > 14 {
                STOP.store(true, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        threads.into_iter().for_each(|t| _ = t.join());
    }
}

fn pick<'a>(s: &Settings, l: &'a Library, monitor: &str) -> &'a Wallpaper {
    let wanted = match s.saver_wallpaper.as_str() {
        "random" => None,
        "" => l.find(s.wallpaper_for(monitor)),
        id => l.find(Some(id)),
    };
    wanted.unwrap_or_else(|| {
        let own: Vec<&Wallpaper> = l.items.iter().filter(|w| w.source == Source::Builtin).collect();
        if own.is_empty() { &l.items[crate::app::random(l.items.len() as u32) as usize] } else { own[crate::app::random(own.len() as u32) as usize] }
    })
}
