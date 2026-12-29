//! AsciiLive for Windows as one small native program: live ASCII wallpapers behind the desktop icons, without a browser in memory.
#![windows_subsystem = "windows"]

mod app;
mod audio;
mod bench;
mod canvas;
mod cells;
mod clock;
mod community;
mod desktop;
mod gallery;
mod grid;
mod host;
mod hotkeys;
mod image;
mod import;
mod js;
mod library;
mod loc;
mod media;
mod net;
mod page;
mod patches;
mod rewrite;
mod saver;
mod server;
mod settings;
mod stats;
mod system;
mod text;
mod tray;
mod updates;
mod video;
mod webgl;
mod win;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Threading::*;
use windows::core::HSTRING;

static TO_FILE: AtomicBool = AtomicBool::new(false);
static DEV: AtomicBool = AtomicBool::new(false);

/// A line for `error.log` in the folder with the settings, or for the console with `--render`
pub fn log(s: &str) {
    if !TO_FILE.load(Ordering::Relaxed) {
        return eprintln!("{s}");
    }
    let path = settings::data_dir().join("error.log");
    // A wallpaper with a mistake in every frame must not fill the disk
    if path.metadata().is_ok_and(|m| m.len() > 1 << 20) {
        _ = std::fs::rename(&path, path.with_extension("old.log"));
    }
    _ = std::fs::create_dir_all(settings::data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        // In one piece, several wallpapers may write at the same time
        _ = f.write_all(format!("[{}] {s}\r\n", win::stamp()).as_bytes());
    }
}

/// `--dev`: developer tools (F12) in the gallery
pub fn dev_mode() -> bool {
    DEV.load(Ordering::Relaxed)
}

/// Folder of the program
pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_path_buf())).unwrap_or_default()
}

/// Folder with `wallpapers` and `ui`: next to the program, or the repository while it is developed
pub fn base_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let own = exe_dir();
        if !own.join("wallpapers").is_dir() && own.parent().is_some_and(|p| p.ends_with("rust/target")) { own.join("../../..").canonicalize().map_or(own, plain) } else { own }
    })
}
/// `\\?\E:\x` as `E:\x`, which every program understands
fn plain(p: PathBuf) -> PathBuf {
    p.to_str().and_then(|s| s.strip_prefix("\\\\?\\")).map(PathBuf::from).unwrap_or(p)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x.eq_ignore_ascii_case(a));
    let after = |a: &str| args.iter().position(|x| x == a).and_then(|i| args.get(i + 1)).cloned();
    if args.first().is_some_and(|a| a == "--render") {
        unsafe { _ = AttachConsole(ATTACH_PARENT_PROCESS) };
        std::process::exit(bench::run(&args[1..]));
    }
    if let Some(d) = after("--data") {
        settings::set_data_dir(std::path::absolute(&d).unwrap_or(d.into()));
    }
    TO_FILE.store(true, Ordering::Relaxed);
    std::panic::set_hook(Box::new(|i| log(&format!("crash: {i}"))));
    unsafe { _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

    // Windows starts screen savers with /s, /p (preview in a small window, not supported) and /c (settings: opens the gallery)
    if let Some(a) = args.first().filter(|a| a.starts_with(['/', '-']) && !a.starts_with("--")) {
        match a[1..].chars().next().map(|c| c.to_ascii_lowercase()) {
            Some('s') => return saver::show(),
            Some('p') => return,
            _ => {}
        }
    }
    DEV.store(has("--dev"), Ordering::Relaxed);

    // The names of the .NET version, so that only one of both runs. A copy with its own folder has its own names.
    let suffix = if settings::own_data_dir() { format!(".{}", &community::sha256(settings::data_dir().to_string_lossy().to_lowercase().as_bytes())[..8]) } else { String::new() };
    let name = |n: &str| HSTRING::from(format!("AsciiLive.{n}{suffix}"));
    unsafe {
        let mutex = CreateMutexW(None, true, &name("SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // It already runs: ask it to show the gallery
            if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &name(if has("--exit") { "Exit" } else { "ShowGallery" })) {
                _ = SetEvent(e);
            }
            return;
        }
        if has("--exit") {
            return;
        }
        listen(&name("ShowGallery"), || app::later(|a| a.show_gallery()));
        // The installer asks this way, before an update or when AsciiLive gets removed
        listen(&name("Exit"), || app::later(|a| a.exit()));
        if !settings::own_data_dir() {
            system::migrate();
        }
        let again = app::run(!has("--tray"));
        if let Ok(m) = mutex {
            _ = ReleaseMutex(m);
            _ = CloseHandle(m);
        }
        if let (true, Ok(exe)) = (again, std::env::current_exe()) {
            _ = std::process::Command::new(exe).spawn();
        }
        // Threads of wallpapers that hang do not matter any more
        std::process::exit(0);
    }
}

fn listen(name: &HSTRING, f: impl Fn() + Send + 'static) {
    let Ok(e) = (unsafe { CreateEventW(None, false, false, name) }) else { return };
    let e = e.0 as isize;
    _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || {
        while unsafe { WaitForSingleObject(HANDLE(e as _), INFINITE) } == WAIT_OBJECT_0 {
            f();
        }
    });
}
