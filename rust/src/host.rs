//! A wallpaper window and the thread that draws into it.
//!
//! The windows belong to the main thread, which always answers Explorer (they are children of its desktop). Scripts run on a
//! thread of their own per window, so a slow wallpaper never holds up the desktop. A window shows one page in its whole life:
//! for another wallpaper the app opens a new window and closes the old one when the new one has something to show.

use crate::desktop::{self, Rect, Target};
use crate::page;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

pub enum Command {
    /// JSON for the page, as from `chrome.webview`
    Message(String),
    Pause(bool),
    /// Something destroyed the picture
    Repaint,
    Resize(i32, i32, f64),
    /// Send the current picture
    Capture(Box<dyn FnOnce(Option<Picture>) + Send>),
    Close,
}
/// Width, height, RGBA
pub type Picture = (u32, u32, Vec<u8>);

pub enum News {
    /// The first picture is there
    Loaded,
    Failed(String),
    /// The thread has ended, nobody draws into the window any more
    Closed,
}

/// Wakes the thread. Closed when neither side needs it any more.
struct Wake(HANDLE);
unsafe impl Send for Wake {}
unsafe impl Sync for Wake {}
impl Drop for Wake {
    fn drop(&mut self) {
        unsafe { _ = CloseHandle(self.0) };
    }
}

pub struct Host {
    pub serial: u32,
    /// Name of the monitor or `*` for a picture across all of them
    pub key: String,
    /// `builtin/matrix`
    pub id: String,
    pub url: String,
    pub area: Rect,
    pub primary: bool,
    pub hwnd: HWND,
    pub loaded: bool,
    pub paused: bool,
    pub target: Option<Target>,
    /// Last mouse message, only changes are sent
    pub mouse: String,
    tx: Sender<Command>,
    wake: Arc<Wake>,
}

pub struct Start {
    pub key: String,
    pub id: String,
    pub url: String,
    pub dir: PathBuf,
    pub shared: PathBuf,
    pub storage: Option<PathBuf>,
    pub lang: String,
    pub area: Rect,
    pub primary: bool,
    pub dpr: f64,
    pub network: page::Network,
    /// Code of people nobody knows: only the engine without a compiler
    pub foreign: bool,
    /// Place behind the icons, None: ordinary window
    pub target: Option<Target>,
    /// New windows go below this one until they have a picture
    pub below: Option<HWND>,
    pub title: String,
    pub paused: bool,
}

const CLASS: PCWSTR = w!("AsciiLive.Wallpaper");

pub fn register() {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: crate::app::instance(), lpszClassName: CLASS, hIcon: crate::app::icon(false), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
    }
}

extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                _ = ValidateRect(Some(h), None);
                let h = h.0 as isize;
                crate::app::later(move |a| a.repaint(HWND(h as _)));
                return LRESULT(0);
            }
            WM_SIZE if wp.0 != SIZE_MINIMIZED as usize => {
                let (id, w, hh) = (h.0 as isize, lp.0 as i32 & 0xffff, lp.0 as i32 >> 16 & 0xffff);
                crate::app::later(move |a| a.resized(HWND(id as _), w, hh));
            }
            WM_CLOSE => {
                let h = h.0 as isize;
                crate::app::later(move |a| a.closed_by_user(HWND(h as _)));
                return LRESULT(0);
            }
            // The desktop keeps the keyboard and the mouse
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

impl Host {
    pub fn open(s: Start) -> Result<Host, String> {
        static SERIAL: AtomicU32 = AtomicU32::new(1);
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        unsafe {
            let title = HSTRING::from(&s.title);
            let hwnd = match s.target {
                Some(_) => CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, &title, WS_POPUP, -32000, -32000, s.area.w, s.area.h, None, None, Some(crate::app::instance()), None),
                None => CreateWindowExW(WS_EX_APPWINDOW, CLASS, &title, WS_OVERLAPPEDWINDOW, s.area.x, s.area.y, s.area.w, s.area.h, None, None, Some(crate::app::instance()), None),
            }
            .map_err(|e| e.message())?;
            let (mut w, mut h) = (s.area.w, s.area.h);
            match &s.target {
                Some(t) => {
                    // Below the old picture until there is a new one
                    let t = Target { after: s.below.unwrap_or(t.after), ..*t };
                    if !desktop::attach(hwnd, &t, s.area) {
                        crate::log(&format!("the desktop did not take the window for {}", s.key));
                    }
                }
                None => {
                    _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    let mut r = RECT::default();
                    _ = GetClientRect(hwnd, &mut r);
                    (w, h) = (r.right.max(1), r.bottom.max(1));
                }
            }
            let wake = Arc::new(Wake(CreateEventW(None, false, false, None).map_err(|e| e.message())?));
            let (tx, rx) = channel();
            let options = page::Options {
                dir: s.dir,
                shared: s.shared,
                url: s.url.clone(),
                lang: s.lang,
                w,
                h,
                dpr: s.dpr,
                storage: s.storage,
                out: page::Out::Window(hwnd),
                simulated: false,
                interpreter: s.foreign,
                network: s.network,
                before: String::new(),
            };
            let (own, paused) = (wake.clone(), s.paused);
            // `Options` holds the window handle, which may be used from every thread
            let options = Carry(options);
            std::thread::Builder::new()
                .name("wallpaper".into())
                .stack_size(4 << 20)
                .spawn(move || {
                    let o = { options }.0;
                    run(o, rx, &own, paused, serial);
                    crate::app::later(move |a| a.news(serial, News::Closed));
                })
                .map_err(|e| e.to_string())?;
            Ok(Host { serial, key: s.key, id: s.id, url: s.url, area: s.area, primary: s.primary, hwnd, loaded: false, paused, target: s.target, mouse: String::new(), tx, wake })
        }
    }

    pub fn send(&self, c: Command) {
        if self.tx.send(c).is_ok() {
            unsafe { _ = SetEvent(self.wake.0) };
        }
    }
    pub fn pause(&mut self, p: bool) {
        if self.paused != p {
            self.paused = p;
            self.send(Command::Pause(p));
        }
    }
    /// Is the window still where it belongs? Explorer may have been restarted.
    pub fn alive(&self) -> bool {
        match &self.target {
            Some(t) => desktop::alive(self.hwnd, t),
            None => unsafe { IsWindow(Some(self.hwnd)).as_bool() },
        }
    }
    /// Back behind the icons if Explorer has put the picture of Windows between them
    pub fn stay_in_front(&self) {
        if self.target.as_ref().is_some_and(|t| desktop::covered_by_windows(self.hwnd, t)) {
            self.to_front();
        }
    }
    /// Directly behind the icons
    pub fn to_front(&self) {
        if let Some(t) = &self.target {
            desktop::place(self.hwnd, t, self.area);
        }
    }
}

struct Carry(page::Options);
unsafe impl Send for Carry {}

/// The life of a page
fn run(mut o: page::Options, rx: Receiver<Command>, wake: &Wake, mut paused: bool, serial: u32) {
    unsafe {
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // Programs in front come first
        _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let news = |n| crate::app::later(move |a| a.news(serial, n));
    if let Err(e) = page::open(o.clone()) {
        return news(News::Failed(e));
    }
    // The first picture is drawn even while the wallpaper rests
    let timer = unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0)) }.unwrap_or_default();
    let (mut loaded, mut resting) = (false, false);
    'life: loop {
        while let Ok(c) = rx.try_recv() {
            match c {
                Command::Message(m) => page::message(&m),
                Command::Pause(p) => paused = p,
                Command::Repaint => page::repaint(),
                Command::Resize(w, h, dpr) => {
                    (o.w, o.h, o.dpr) = (w, h, dpr);
                    page::resize(w, h, dpr);
                }
                Command::Capture(f) => {
                    if resting {
                        page::pause(false);
                    }
                    f(page::capture());
                    if resting {
                        page::pause(true);
                    }
                }
                Command::Close => break 'life,
            }
        }
        if loaded && paused != resting {
            resting = paused;
            page::pause(paused);
            if paused {
                page::tidy();
            }
        }
        let wait = page::pump();
        if !loaded && page::painted() {
            loaded = true;
            page::tidy();
            news(News::Loaded);
        }
        let mut again = page::lost();
        if let Some(u) = page::wants_to_go() {
            // Only within its own folder, e.g. to itself again
            if folder(&u) == folder(&o.url) {
                o.url = u;
                again = true;
            }
        }
        if again {
            page::close();
            std::thread::sleep(std::time::Duration::from_millis(300));
            if let Err(e) = page::open(o.clone()) {
                return news(News::Failed(e));
            }
            resting = false;
            continue;
        }
        unsafe {
            let mut on = vec![wake.0];
            on.extend(page::event());
            if wait.is_finite() {
                let due = -((wait * 10_000.0) as i64).max(1);
                _ = SetWaitableTimer(timer, &due, 0, None, None, false);
                on.push(timer);
            }
            WaitForMultipleObjects(&on, false, INFINITE);
        }
    }
    page::close();
    unsafe { _ = CloseHandle(timer) };
}

/// `https://host/folder` of an address
fn folder(url: &str) -> &str {
    url.match_indices('/').nth(3).map_or(url, |(i, _)| &url[..i])
}
