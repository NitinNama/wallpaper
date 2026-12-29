//! Heart of the program: lives next to the clock, knows the settings and the library, and has one wallpaper window per monitor.
//!
//! Everything runs on the main thread. Work reaches the app as closures: `later` runs one with the app, `free` runs one without it
//! (for everything that waits for the user, because Windows goes on delivering messages meanwhile).

use crate::audio::{self, Audio};
use crate::clock::{self, Phase, Pomodoro};
use crate::desktop::{self, Monitor, Mouse, Rect, Rest, Target};
use crate::gallery::Gallery;
use crate::host::{Command, Host, News, Start};
use crate::hotkeys::Hotkeys;
use crate::library::{self, Library, Source, UrlOptions, Wallpaper};
use crate::media::{self, Media};
use crate::settings::{self, EmbedMode, Settings, Values};
use crate::tray::{self, Menu, Tray};
use crate::{loc, stats, system, updates, win};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

// ---------------------------------------------------------------- Tasks

enum Task {
    With(Box<dyn FnOnce(&mut App) + Send>),
    Free(Box<dyn FnOnce() + Send>),
}
static TASKS: Mutex<VecDeque<Task>> = Mutex::new(VecDeque::new());
static MAIN: AtomicIsize = AtomicIsize::new(0);
thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}
const RUN: u32 = WM_APP + 2;

fn add(t: Task) {
    TASKS.lock().unwrap().push_back(t);
    let h = MAIN.load(Ordering::Relaxed);
    if h != 0 {
        unsafe { _ = PostMessageW(Some(HWND(h as _)), RUN, WPARAM(0), LPARAM(0)) };
    }
}
/// Runs soon on the main thread. Can be called from every thread.
pub fn later(f: impl FnOnce(&mut App) + Send + 'static) {
    add(Task::With(Box::new(f)));
}
/// The same for work that waits for the user, like dialogs. The app is not borrowed meanwhile.
pub fn free(f: impl FnOnce() + Send + 'static) {
    add(Task::Free(Box::new(f)));
}
/// The app from inside of a `free` task
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn run_tasks() {
    loop {
        // Inside of a borrow the outer loop goes on with the tasks
        if APP.with(|a| a.try_borrow_mut().is_err()) {
            return;
        }
        let Some(t) = TASKS.lock().unwrap().pop_front() else { return };
        match t {
            Task::Free(f) => f(),
            Task::With(f) => _ = with(f),
        }
    }
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }.unwrap_or_default().into()
}
/// The icon of the program (number 1 in assets/app.rc)
pub fn icon(small: bool) -> HICON {
    unsafe {
        let (x, y) = if small { (SM_CXSMICON, SM_CYSMICON) } else { (SM_CXICON, SM_CYICON) };
        let dpi = windows::Win32::UI::HiDpi::GetDpiForSystem();
        LoadImageW(Some(instance()), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetricsForDpi(x, dpi), GetSystemMetricsForDpi(y, dpi), LR_SHARED).map(|h| HICON(h.0)).unwrap_or_default()
    }
}

// ---------------------------------------------------------------- Timers

const HEALTH: usize = 1;
const DISPLAY: usize = 2;
const WATCH: usize = 3;
const MOUSE: usize = 4;
const SYSTEM: usize = 5;
const UPDATE: usize = 6;
const PLAYLIST: usize = 7;
const PERF: usize = 8;
const LOCK: usize = 9;
const POMODORO: usize = 10;
const DAY_NIGHT: usize = 11;
const PLACE: usize = 12;
const TRIM: usize = 13;

/// Sets a timer, None stops it.
fn timer(id: usize, ms: Option<u64>) {
    let h = HWND(MAIN.load(Ordering::Relaxed) as _);
    unsafe {
        match ms {
            Some(ms) => _ = SetTimer(Some(h), id, ms.min(0x7FFF_FFFF) as u32, None),
            None => _ = KillTimer(Some(h), id),
        }
    }
}

// ---------------------------------------------------------------- The app

/// Key of the window with one picture across all monitors
const SPAN: &str = "*";

pub struct App {
    pub hwnd: HWND,
    pub settings: Settings,
    pub library: Library,
    pub gallery: Option<Gallery>,
    pub tray: Tray,
    pub hotkeys: Hotkeys,
    hosts: Vec<Host>,
    /// They go on until their successor has a picture
    retired: Vec<Host>,
    /// Windows whose thread is about to end
    closing: Vec<Host>,
    /// Addresses that do not work, so they are not tried again and again
    broken: HashSet<String>,
    target: Option<Target>,
    /// The monitors for which the windows were made
    layout: Vec<(String, Rect, f64)>,
    hidden: HashSet<String>,
    display_off: bool,
    mouse: Mouse,
    mouse_every: Option<u64>,
    audio: Option<Audio>,
    media: Option<Media>,
    system: Option<stats::System>,
    perf: stats::Own,
    pomodoro: Pomodoro,
    phase: i64,
    is_day: Option<bool>,
    located: Option<Instant>,
    locating: bool,
    lock_busy: bool,
    attempts: u32,
    warned: bool,
    exiting: bool,
    pub importing: bool,
    pub updates: updates::State,
    pub restart: bool,
}

/// A place for a wallpaper window
struct Slot {
    key: String,
    monitor: Monitor,
    area: Rect,
}

/// Registers the windows and runs until the user ends the program. Returns whether it should start again.
pub fn run(show_gallery: bool) -> bool {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: instance(), lpszClassName: w!("AsciiLive.Main"), hIcon: icon(false), ..Default::default() };
        RegisterClassW(&class);
        crate::host::register();
        // Not a message-only window: those get no news about monitors, colours and restarts of Explorer
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("AsciiLive.Main"), w!("AsciiLive"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance()), None) else { return false };
        MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
        let (settings, known) = Settings::load();
        loc::set(&settings.language);
        let mut library = Library::default();
        library.scan();
        let mut app = App {
            hwnd,
            settings,
            library,
            gallery: None,
            tray: Tray::new(hwnd),
            hotkeys: Hotkeys::default(),
            hosts: Vec::new(),
            retired: Vec::new(),
            closing: Vec::new(),
            broken: HashSet::new(),
            target: None,
            layout: Vec::new(),
            hidden: HashSet::new(),
            display_off: false,
            mouse: Mouse::default(),
            mouse_every: None,
            audio: None,
            media: None,
            system: None,
            perf: stats::Own::default(),
            pomodoro: Pomodoro::default(),
            phase: 0,
            is_day: None,
            located: None,
            locating: false,
            lock_busy: false,
            attempts: 0,
            warned: false,
            exiting: false,
            importing: false,
            updates: updates::State::default(),
            restart: false,
        };
        app.start(!known);
        if show_gallery || !known {
            app.show_gallery();
        }
        APP.set(Some(app));
        system::watch_display(hwnd);
        run_tasks();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // Everything that belongs to the app goes before the process does
        APP.take().is_some_and(|a| a.restart)
    }
}

extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static TASKBAR: AtomicU32 = AtomicU32::new(0);
    match msg {
        WM_CREATE => TASKBAR.store(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }, Ordering::Relaxed),
        RUN => run_tasks(),
        tray::MESSAGE => tray::event(wp, lp),
        WM_TIMER => later(move |a| a.tick(wp.0)),
        WM_HOTKEY => later(move |a| a.hotkey(wp.0)),
        WM_DISPLAYCHANGE => timer(DISPLAY, Some(1200)),
        // Colours, and the work area when the taskbar moves
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => later(|a| a.preferences_changed()),
        WM_POWERBROADCAST => {
            if let Some(off) = system::display_state(wp, lp) {
                later(move |a| {
                    a.display_off = off;
                    a.update_pause();
                });
            }
            return LRESULT(1);
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION if wp.0 != 0 => _ = with(|a| a.settings.save()),
        m if m != 0 && m == TASKBAR.load(Ordering::Relaxed) => later(|a| {
            a.tray.add();
            a.attempts = 0;
            a.sync(true);
        }),
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}

/// Monitors with their names `Monitor 1`, `Monitor 2` … from left to right
pub fn monitors() -> Vec<(Monitor, String)> {
    desktop::monitors().into_iter().enumerate().map(|(i, m)| (m, loc::fill("monitor", &[&(i + 1).to_string()]))).collect()
}

/// Place and scale of all monitors
fn layout() -> Vec<(String, Rect, f64)> {
    desktop::monitors().into_iter().map(|m| (m.name, m.area, scale(&m.area))).collect()
}

fn scale(area: &Rect) -> f64 {
    use windows::Win32::Graphics::Gdi::*;
    let (mut x, mut y) = (96, 96);
    unsafe {
        let m = MonitorFromPoint(POINT { x: area.x + area.w / 2, y: area.y + area.h / 2 }, MONITOR_DEFAULTTONEAREST);
        _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    x as f64 / 96.0
}

fn all(monitor: Option<&str>) -> bool {
    matches!(monitor, None | Some("" | "all" | "span"))
}

impl App {
    fn start(&mut self, first: bool) {
        self.apply_hotkeys();
        let p = &self.settings.playlist;
        if p.enabled && p.interval <= 0 && self.playlist().len() > 1 {
            // "At every start"
            self.playlist_step(1, false);
        }
        self.playlist_timer();
        if self.settings.day_night.enabled {
            self.check_day_night(false, false);
            timer(DAY_NIGHT, Some(20_000));
        }
        timer(HEALTH, Some(2000));
        timer(WATCH, Some(1000));
        timer(UPDATE, Some(15_000));
        self.watch();
        self.sync(false);
        self.update_location(false);
        if first {
            self.settings.save();
        }
        std::thread::spawn(|| {
            updates::clean_up();
            crate::saver::refresh();
        });
    }

    fn tick(&mut self, id: usize) {
        if self.exiting {
            return;
        }
        match id {
            HEALTH => self.check_health(),
            DISPLAY => {
                timer(DISPLAY, None);
                // Windows also reports a change when a window moves behind the icons
                if self.layout != layout() {
                    self.sync(true);
                } else {
                    self.hosts.iter().filter(|h| h.loaded).for_each(Host::to_front);
                }
            }
            WATCH => self.watch(),
            MOUSE => self.pump_mouse(),
            SYSTEM => self.pump_system(),
            UPDATE => {
                timer(UPDATE, Some(6 * 3600 * 1000));
                if self.settings.check_updates {
                    updates::check(self, false);
                }
            }
            PLAYLIST if !self.settings.paused => self.playlist_step(1, true),
            PERF => self.pump_perf(),
            LOCK => {
                timer(LOCK, None);
                self.set_lock_screen(false);
            }
            POMODORO => self.check_pomodoro(),
            DAY_NIGHT => self.check_day_night(true, false),
            PLACE => {
                // Explorer may have moved something meanwhile
                timer(PLACE, None);
                self.hosts.iter().filter(|h| h.loaded).for_each(Host::to_front);
            }
            TRIM => {
                timer(TRIM, None);
                stats::trim();
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ Windows

    fn slots(&self) -> Vec<Slot> {
        let all = desktop::monitors();
        if self.settings.span && all.len() > 1 && self.settings.embed_mode != EmbedMode::Window {
            let main = all.iter().find(|m| m.primary).unwrap_or(&all[0]).clone();
            return vec![Slot { key: SPAN.into(), monitor: main, area: desktop::whole_desktop() }];
        }
        all.into_iter()
            .map(|m| {
                let area = if self.settings.embed_mode == EmbedMode::Window {
                    let (w, h) = (m.work.w * 3 / 4, m.work.h * 3 / 4);
                    Rect { x: m.work.x + (m.work.w - w) / 2, y: m.work.y + (m.work.h - h) / 2, w, h }
                } else {
                    m.area
                };
                Slot { key: m.name.clone(), monitor: m, area }
            })
            .collect()
    }
    fn wallpaper_at(&self, key: &str) -> Option<&Wallpaper> {
        let id = if key == SPAN { self.settings.default_wallpaper.as_deref() } else { self.settings.wallpaper_for(key) };
        self.library.find(Some(id?))
    }

    /// The pet lives on the primary monitor and walks on the edge of the taskbar.
    fn url_for(&self, w: &Wallpaper, slot: &Slot) -> String {
        let pet = if slot.monitor.primary { self.settings.pet.as_str() } else { "" };
        let theme = if self.settings.color_theme == "accent" { win::accent() } else { self.settings.color_theme.clone() };
        let location = self.settings.location().filter(|_| w.source != Source::Community);
        let o = UrlOptions { fps: self.settings.fps(), lang: loc::lang(), theme: &theme, location: location.as_deref(), pet, pet_floor: (slot.area.bottom() - slot.monitor.work.bottom()).max(0) };
        w.build_url(&self.settings.values(&w.id), &o)
    }

    /// Brings the windows in line with the settings: opens missing ones, closes needless ones and replaces changed ones.
    /// `rebuild` starts from scratch, after a change of the monitors or a restart of Explorer.
    pub fn sync(&mut self, rebuild: bool) {
        if self.exiting {
            return;
        }
        let mut refresh = false;
        if rebuild {
            refresh = !self.hosts.is_empty();
            self.close_all();
            self.target = None;
        }
        self.layout = layout();
        let test = self.settings.embed_mode == EmbedMode::Window;
        let slots = self.slots();
        let wanted: Vec<(Slot, Option<Wallpaper>)> = slots.into_iter().map(|s| (self.wallpaper_at(&s.key).cloned(), s)).map(|(w, s)| (s, w)).collect();
        // When every monitor gets a wallpaper again, the old windows go on until the new ones have a picture. The picture of Windows
        // must not be set in that case: Explorer draws it with a delay, and on top of windows that were just added.
        let full = !test && !wanted.is_empty() && wanted.iter().all(|w| w.1.is_some());

        for h in std::mem::take(&mut self.hosts) {
            if h.alive() && wanted.iter().any(|(s, w)| s.key == h.key && w.is_some() && s.area == h.area) {
                self.hosts.push(h);
            } else {
                refresh = true;
                self.retire(h, full);
            }
        }
        let any = wanted.iter().any(|w| w.1.is_some());
        if !test && any && self.target.is_none_or(|t| !unsafe { IsWindow(Some(t.parent)) }.as_bool()) {
            self.target = desktop::find(self.settings.embed_mode);
            if self.target.is_none() {
                // Explorer may just be starting, the health check tries again
                if !std::mem::replace(&mut self.warned, true) {
                    self.tray.balloon(&loc::get("noDesktop"), true);
                }
                return self.notify_status();
            }
        }
        if refresh && !full {
            desktop::refresh(self.target.as_ref());
        }

        for (slot, w) in wanted {
            let Some(w) = w else { continue };
            let url = self.url_for(&w, &slot);
            let old = self.hosts.iter().position(|h| h.key == slot.key);
            if old.is_some_and(|i| self.hosts[i].url == url) || self.broken.contains(&url) {
                continue;
            }
            if let Some(i) = old {
                let h = self.hosts.remove(i);
                self.retire(h, true);
            }
            let below = self.retired.iter().find(|r| r.key == slot.key).map(|r| r.hwnd);
            let start = Start {
                key: slot.key,
                id: w.id.clone(),
                url,
                dir: w.folder.clone(),
                shared: library::builtin_dir().join("_shared"),
                storage: Some(settings::data_dir().join("storage").join(format!("{}.json", w.id.replace('/', "-")))),
                lang: loc::lang().into(),
                area: slot.area,
                primary: slot.monitor.primary,
                dpr: scale(&slot.area),
                network: match w.source {
                    Source::Builtin => crate::page::Network::Weather,
                    Source::User if self.settings.user_network => crate::page::Network::All,
                    _ => crate::page::Network::None,
                },
                foreign: w.source == Source::Community,
                target: if test { None } else { self.target },
                below,
                title: if test { loc::get("testWindow") } else { "AsciiLive".into() },
                paused: false,
            };
            match Host::open(start) {
                Ok(h) => self.hosts.push(h),
                Err(e) => crate::log(&format!("{}: {e}", w.id)),
            }
        }
        self.update_pause();
        self.notify_status();
    }

    /// Lets a window go on until its successor has a picture, or closes it right away.
    fn retire(&mut self, h: Host, wait: bool) {
        // One that never had a picture has nothing to bridge the time with
        if wait && h.loaded && h.alive() { self.retired.push(h) } else { self.close(h) }
    }
    fn close(&mut self, h: Host) {
        unsafe { _ = ShowWindow(h.hwnd, SW_HIDE) };
        h.send(Command::Close);
        self.closing.push(h);
    }
    fn close_all(&mut self) {
        for h in std::mem::take(&mut self.hosts).into_iter().chain(std::mem::take(&mut self.retired)) {
            self.close(h);
        }
    }

    /// A window has news.
    pub fn news(&mut self, serial: u32, n: News) {
        match n {
            News::Closed => {
                self.closing.retain(|h| {
                    if h.serial == serial {
                        unsafe { _ = DestroyWindow(h.hwnd) };
                    }
                    h.serial != serial
                });
                if self.exiting && self.closing.is_empty() {
                    unsafe { PostQuitMessage(0) };
                }
                timer(TRIM, Some(3000));
            }
            News::Loaded => {
                let Some(i) = self.hosts.iter().position(|h| h.serial == serial) else { return };
                let h = &mut self.hosts[i];
                h.loaded = true;
                h.to_front();
                // It was drawn while the old window still covered it
                h.send(Command::Repaint);
                let key = h.key.clone();
                let (old, rest) = std::mem::take(&mut self.retired).into_iter().partition(|r| r.key == key);
                self.retired = rest;
                for r in Vec::into_iter(old) {
                    self.close(r);
                }
                self.warned = false;
                self.media = None; // the album picture has to be sent again
                self.update_pause();
                timer(PLACE, Some(1500));
                timer(TRIM, Some(5000));
            }
            News::Failed(e) => {
                let Some(i) = self.hosts.iter().position(|h| h.serial == serial) else { return };
                let h = self.hosts.remove(i);
                crate::log(&format!("{}: {e}", h.id));
                self.broken.insert(h.url.clone());
                let name = self.library.find(Some(&h.id)).map_or(h.id.clone(), |w| w.local_name(loc::lang()));
                self.notify(&format!("{}: {}", name, e.lines().next().unwrap_or("")));
                // The old picture stays
                if let Some(r) = self.retired.iter().position(|r| r.key == h.key) {
                    let r = self.retired.remove(r);
                    self.hosts.push(r);
                }
                self.close(h);
                self.update_pause();
            }
        }
    }

    pub fn repaint(&mut self, hwnd: HWND) {
        if let Some(h) = self.hosts.iter().chain(&self.retired).find(|h| h.hwnd == hwnd) {
            h.send(Command::Repaint);
        }
    }
    /// Only test windows can be resized.
    pub fn resized(&mut self, hwnd: HWND, w: i32, h: i32) {
        if let Some(host) = self.hosts.iter().find(|x| x.hwnd == hwnd && x.target.is_none()) {
            host.send(Command::Resize(w.max(1), h.max(1), scale(&host.area)));
        }
    }
    pub fn closed_by_user(&mut self, hwnd: HWND) {
        if let Some(i) = self.hosts.iter().position(|x| x.hwnd == hwnd) {
            let h = self.hosts.remove(i);
            self.close(h);
        }
    }

    /// Notices a restart of Explorer or a lost window and puts everything back.
    fn check_health(&mut self) {
        if self.settings.embed_mode == EmbedMode::Window {
            return;
        }
        let slots = self.slots();
        let wanted: Vec<&Slot> = slots.iter().filter(|s| self.wallpaper_at(&s.key).is_some_and(|w| !self.broken.contains(&self.url_for(w, s)))).collect();
        if self.hosts.iter().all(Host::alive) && wanted.iter().all(|s| self.hosts.iter().any(|h| h.key == s.key)) {
            self.attempts = 0;
            return;
        }
        self.attempts += 1;
        // Gives up after about a minute
        if self.attempts <= 30 {
            self.sync(true);
        }
    }

    // ------------------------------------------------------------ Rest and data

    /// Looks which monitors can be seen.
    fn watch(&mut self) {
        self.hosts.iter().filter(|h| h.loaded).for_each(Host::stay_in_front);
        let hidden = if self.settings.embed_mode == EmbedMode::Window {
            HashSet::new()
        } else {
            desktop::hidden_monitors(Rest { fullscreen: self.settings.pause_on_fullscreen, covered: self.settings.pause_when_covered, battery: self.settings.pause_on_battery })
        };
        if hidden != self.hidden {
            self.hidden = hidden;
            self.update_pause();
            self.post_status();
        }
    }

    fn update_pause(&mut self) {
        let everything = self.settings.paused || self.display_off;
        let all_hidden = desktop::monitors().iter().all(|m| self.hidden.contains(&m.name));
        for h in self.hosts.iter_mut().chain(&mut self.retired) {
            h.pause(everything || if h.key == SPAN { all_hidden } else { self.hidden.contains(&h.key) });
        }
        if !self.hosts.is_empty() && self.hosts.iter().all(|h| h.paused && h.loaded) {
            timer(TRIM, Some(5000));
        }
        self.update_sources();
    }

    /// Windows that run and whose wallpaper fits
    fn running<'a>(&'a self, f: impl Fn(&Self, &Host, &Wallpaper) -> bool + 'a) -> impl Iterator<Item = &'a Host> {
        self.hosts.iter().filter(move |h| !h.paused && self.library.find(Some(&h.id)).is_some_and(|w| f(self, h, w)))
    }
    fn has_tile(&self, w: &Wallpaper, key: &str) -> bool {
        w.has_tile(key, &self.settings.values(&w.id))
    }
    fn send(&self, message: &str, f: impl Fn(&Self, &Host, &Wallpaper) -> bool) {
        self.running(f).for_each(|h| h.send(Command::Message(message.into())));
    }

    /// Data sources only run while a visible wallpaper needs them.
    fn update_sources(&mut self) {
        let on = |yes: bool| yes && !self.exiting;
        let audio = on(self.running(|a, _, w| w.uses_audio(&a.settings.values(&w.id))).next().is_some());
        let media = on(self.running(|a, _, w| a.has_tile(w, "mediaTile")).next().is_some());
        let system = on(self.running(|a, _, w| a.has_tile(w, "systemTile")).next().is_some());
        let mouse = on(self.settings.embed_mode != EmbedMode::Window && self.running(Self::needs_mouse).next().is_some());
        // Games ask as often as they draw, otherwise they feel slow
        let every = if self.running(|_, _, w| w.is_game()).next().is_some() { 15 } else { 33 };

        if audio != self.audio.is_some() {
            self.audio = audio.then(|| audio::start(|m| later(move |a| a.send(&m, |a, _, w| w.uses_audio(&a.settings.values(&w.id))))));
        }
        if media != self.media.is_some() {
            self.media = media.then(|| media::start(|m| later(move |a| a.send(&m, |a, _, w| a.has_tile(w, "mediaTile")))));
        }
        if system != self.system.is_some() {
            self.system = system.then(stats::System::default);
            timer(SYSTEM, system.then_some(2000));
            if system {
                self.pump_system();
            }
        }
        let mouse = mouse.then_some(every);
        if mouse != self.mouse_every {
            self.mouse_every = mouse;
            self.hosts.iter_mut().for_each(|h| h.mouse.clear());
            timer(MOUSE, mouse);
        }
        self.push_pomodoro();
    }
    fn needs_mouse(&self, h: &Host, w: &Wallpaper) -> bool {
        w.uses_mouse() || (h.primary && !self.settings.pet.is_empty())
    }

    fn pump_system(&mut self) {
        if let Some(s) = &mut self.system {
            let m = s.json();
            self.send(&m, |a, _, w| a.has_tile(w, "systemTile"));
        }
    }

    fn pump_mouse(&mut self) {
        let m = self.mouse.read();
        let mut out = Vec::new();
        for h in self.running(Self::needs_mouse) {
            let inside = m.desktop && h.area.has(m.x, m.y);
            let at = |down: bool| format!("{{\"type\":\"mouse\",\"inside\":true,\"down\":{down},\"x\":{},\"y\":{}}}", m.x - h.area.x, m.y - h.area.y);
            let now = if inside { at(m.down) } else { "{\"type\":\"mouse\",\"inside\":false,\"down\":false}".into() };
            let tapped = inside && m.tapped;
            if tapped {
                h.send(Command::Message(at(true)));
            }
            if tapped || h.mouse != now {
                h.send(Command::Message(now.clone()));
                out.push((h.serial, now));
            }
        }
        for (serial, now) in out {
            if let Some(h) = self.hosts.iter_mut().find(|h| h.serial == serial) {
                h.mouse = now;
            }
        }
    }

    // ------------------------------------------------------------ Pomodoro

    fn pomodoro_wallpaper(&self) -> Option<&Wallpaper> {
        desktop::monitors().iter().filter_map(|m| self.library.find(self.settings.wallpaper_for(&m.name))).find(|w| self.has_tile(w, "pomodoroTile"))
    }
    fn pomodoro_plan(&self) -> clock::Plan {
        clock::plan(&self.pomodoro_wallpaper().map(|w| self.settings.values(&w.id)).unwrap_or_default())
    }
    /// `reset`, everything else starts or stops the timer
    pub fn pomodoro(&mut self, action: &str) {
        if action == "reset" {
            self.pomodoro.reset();
        } else {
            if self.pomodoro_wallpaper().is_none() && !self.pomodoro.running() {
                return self.notify(&loc::get("pomodoroNoTile"));
            }
            self.pomodoro.toggle();
        }
        self.phase = self.pomodoro.phase(self.pomodoro_plan()).0;
        timer(POMODORO, self.pomodoro.running().then_some(1000));
        self.push_pomodoro();
    }
    fn push_pomodoro(&self) {
        self.send(&self.pomodoro.json(), |a, _, w| a.has_tile(w, "pomodoroTile"));
    }
    /// Tells when a phase is over, also while the desktop is covered.
    fn check_pomodoro(&mut self) {
        let (i, phase) = self.pomodoro.phase(self.pomodoro_plan());
        if i != self.phase {
            self.phase = i;
            self.tray.balloon(&loc::get(match phase { Phase::Focus => "pomodoroFocus", Phase::Short => "pomodoroShort", Phase::Long => "pomodoroLong" }), false);
        }
    }

    // ------------------------------------------------------------ Colours, place, day and night

    fn preferences_changed(&mut self) {
        if self.settings.color_theme == "accent" || !self.settings.pet.is_empty() {
            self.sync(false); // only does something when an address changed
        }
    }

    /// Asks for the place when a wallpaper or the change of day and night needs it, at most every 6 hours.
    fn update_location(&mut self, force: bool) {
        let d = &self.settings.day_night;
        if !(d.enabled && d.by_sun) && !self.settings.values.values().any(library::wants_location) {
            // Not needed any more, so it is not kept either
            if self.settings.location_lat.is_some() {
                (self.settings.location_lat, self.settings.location_lon) = (None, None);
                self.settings.save();
            }
            self.located = None;
            return;
        }
        if self.locating || self.exiting || (!force && self.located.is_some_and(|t| t.elapsed() < Duration::from_secs(6 * 3600))) {
            return;
        }
        self.locating = true;
        std::thread::spawn(|| {
            let r = system::locate();
            later(move |a| a.located(r));
        });
    }
    fn located(&mut self, r: Result<(f64, f64), &'static str>) {
        self.locating = false;
        let first = self.settings.location_lat.is_none();
        match r {
            Err(text) if first => self.notify(&loc::get(text)),
            Err(_) => {}
            Ok((lat, lon)) => {
                self.located = Some(Instant::now());
                if (self.settings.location_lat, self.settings.location_lon) == (Some(lat), Some(lon)) {
                    return;
                }
                (self.settings.location_lat, self.settings.location_lon) = (Some(lat), Some(lon));
                self.settings.save();
                self.sync(false);
                self.check_day_night(true, false);
                self.post(json!({"type": "location", "loc": self.settings.location()}));
            }
        }
    }

    /// Changes the wallpaper between day and night. The user's own choice stays until the next change.
    fn check_day_night(&mut self, sync: bool, force: bool) {
        let d = &self.settings.day_night;
        if !d.enabled || self.exiting {
            return;
        }
        if d.by_sun && self.located.is_some_and(|t| t.elapsed() > Duration::from_secs(24 * 3600)) {
            self.update_location(false);
        }
        let place = self.settings.location_lat.zip(self.settings.location_lon);
        let d = &self.settings.day_night;
        let day = clock::is_day(d, win::now(), win::utc_offset(), place);
        if !force && self.is_day == Some(day) {
            return;
        }
        self.is_day = Some(day);
        let id = if day { d.day.clone() } else { d.night.clone() };
        if self.library.find(Some(&id)).is_none() {
            return;
        }
        self.settings.default_wallpaper = Some(id);
        self.settings.monitor_wallpapers.clear();
        self.settings.save();
        if sync {
            self.changed();
        }
    }
    /// Another wallpaper was set
    fn changed(&mut self) {
        self.attempts = 0;
        self.sync(false);
        self.schedule_lock_screen();
    }

    pub fn set_day_night(&mut self, o: &Value) {
        let known = |k: &str| o[k].as_str().filter(|i| self.library.find(Some(i)).is_some()).map(str::to_string);
        let (day, night) = (known("day"), known("night"));
        let d = &mut self.settings.day_night;
        d.enabled = o["enabled"].as_bool().unwrap_or(d.enabled);
        d.by_sun = o["bySun"].as_bool().unwrap_or(d.by_sun);
        d.day = day.unwrap_or(std::mem::take(&mut d.day));
        d.night = night.unwrap_or(std::mem::take(&mut d.night));
        d.day_start = o["dayStart"].as_str().map_or(std::mem::take(&mut d.day_start), str::to_string);
        d.night_start = o["nightStart"].as_str().map_or(std::mem::take(&mut d.night_start), str::to_string);
        let on = d.enabled;
        // The playlist and this would overwrite each other
        if on && self.settings.playlist.enabled {
            self.settings.playlist.enabled = false;
            self.playlist_timer();
        }
        self.settings.save();
        self.is_day = None;
        timer(DAY_NIGHT, on.then_some(20_000));
        self.check_day_night(true, true);
        self.update_location(false);
        self.post_state(None);
    }

    // ------------------------------------------------------------ What the gallery and the menu do

    /// `monitor`: `all`, `span` for one picture across all, or the name of a monitor
    pub fn apply(&mut self, id: &str, values: Option<Values>, monitor: Option<&str>) {
        if self.library.find(Some(id)).is_none() {
            return;
        }
        if let Some(v) = values {
            self.settings.values.insert(id.into(), v);
        }
        self.settings.span = monitor == Some("span");
        if all(monitor) {
            self.settings.default_wallpaper = Some(id.into());
            self.settings.monitor_wallpapers.clear();
        } else {
            self.settings.monitor_wallpapers.insert(monitor.unwrap().into(), id.into());
        }
        self.settings.paused = false;
        self.settings.save();
        self.broken.clear();
        // The same wallpaper once more really loads it again
        for h in std::mem::take(&mut self.hosts) {
            if h.id == id && (all(monitor) || monitor == Some(&h.key)) { self.retire(h, true) } else { self.hosts.push(h) }
        }
        self.changed();
        self.playlist_timer(); // the choice stays for a whole interval
    }

    pub fn set_values(&mut self, id: &str, values: Values) {
        self.settings.values.insert(id.into(), values);
        self.settings.save();
        self.broken.clear();
        self.sync(false);
        self.update_location(false);
    }

    pub fn stop(&mut self, monitor: Option<&str>) {
        if all(monitor) {
            self.settings.default_wallpaper = None;
            self.settings.monitor_wallpapers.clear();
        } else {
            self.settings.monitor_wallpapers.insert(monitor.unwrap().into(), String::new());
        }
        self.settings.save();
        self.sync(false);
    }

    pub fn set_paused(&mut self, p: bool) {
        self.settings.paused = p;
        self.settings.save();
        self.update_pause();
        self.notify_status();
    }

    pub fn set_setting(&mut self, key: &str, v: &Value) {
        let text = || v.as_str().unwrap_or("").to_string();
        let flag = |d: bool| v.as_bool().unwrap_or(d);
        let s = &mut self.settings;
        match key {
            "autostart" => {
                if let Err(e) = system::set_autostart(flag(false)) {
                    self.toast(&(loc::get("autostartFailed") + &e));
                }
                return;
            }
            "pauseOnFullscreen" => s.pause_on_fullscreen = flag(true),
            "pauseWhenCovered" => s.pause_when_covered = flag(true),
            "pauseOnBattery" => s.pause_on_battery = flag(true),
            "performance" => s.performance = text(),
            "language" => {
                s.language = text();
                loc::set(&s.language);
                self.post_state(None);
            }
            "colorTheme" => s.color_theme = text(),
            "theme" => s.theme = text(),
            "checkUpdates" => s.check_updates = flag(true),
            "hotkeysEnabled" => {
                s.hotkeys_enabled = flag(true);
                self.apply_hotkeys();
                self.post_hotkeys();
            }
            "lockScreenAuto" => {
                s.lock_screen_auto = flag(false);
                self.schedule_lock_screen();
            }
            // Pages get the new permission when they load
            "userNetwork" => {
                s.user_network = flag(false);
                for h in std::mem::take(&mut self.hosts) {
                    if h.id.starts_with("user/") { self.retire(h, true) } else { self.hosts.push(h) }
                }
            }
            "pet" => s.pet = text(),
            "saverOn" | "saverMinutes" => {
                let on = if key == "saverOn" { flag(false) } else { crate::saver::enabled() };
                let minutes = if key == "saverMinutes" { v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(10) as u32 } else { crate::saver::minutes() };
                if let Err(e) = crate::saver::set(on, minutes) {
                    self.toast(&(loc::get("saverFailed") + &e));
                }
                return self.post_state(None);
            }
            "saverWallpaper" => s.saver_wallpaper = text(),
            "embedMode" => s.embed_mode = EmbedMode::from_name(&text()),
            _ => return,
        }
        self.settings.save();
        match key {
            "embedMode" => self.sync(true),
            "pauseOnFullscreen" | "pauseWhenCovered" | "pauseOnBattery" => self.watch(),
            _ => self.sync(false), // loads what has a new address
        }
    }

    pub fn open_folder(&self, target: &str) {
        let path = match target {
            "user" => library::user_dir(),
            "builtin" => library::builtin_dir(),
            "clips" => system::clip_dir(),
            id => match self.library.find(Some(id)) {
                Some(w) => w.folder.clone(),
                None => return,
            },
        };
        if path.is_dir() {
            win::explore(&path, false);
        }
    }

    pub fn rescan(&mut self, select: Option<&str>) {
        self.library.scan();
        self.broken.clear();
        self.post_state(select);
        self.sync(false);
    }

    /// Closes all windows with a wallpaper, before its files change.
    pub fn close_wallpaper(&mut self, id: &str) {
        for h in std::mem::take(&mut self.hosts).into_iter().chain(std::mem::take(&mut self.retired)) {
            if h.id == id { self.close(h) } else { self.hosts.push(h) }
        }
    }
    pub fn forget(&mut self, id: &str) {
        let s = &mut self.settings;
        if s.default_wallpaper.as_deref() == Some(id) {
            s.default_wallpaper = None;
        }
        s.monitor_wallpapers.values_mut().filter(|w| *w == id).for_each(String::clear);
        s.values.remove(id);
        s.save();
        self.close_wallpaper(id);
    }

    // ------------------------------------------------------------ Playlist

    /// Entries of the playlist that still exist
    fn playlist(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.settings.playlist.items.iter().filter(|i| self.library.find(Some(i)).is_some() && seen.insert(i.as_str())).cloned().collect()
    }
    /// 1: next, -1: previous, 0: the current one again
    pub fn playlist_step(&mut self, dir: i64, sync: bool) {
        let items = self.playlist();
        let n = items.len() as i64;
        if n == 0 {
            return;
        }
        let p = &mut self.settings.playlist;
        let now = p.position.rem_euclid(n);
        p.position = if dir > 0 && p.shuffle && n > 1 { (now + 1 + random(n as u32 - 1) as i64) % n } else { (now + dir).rem_euclid(n) };
        let (at, each) = (p.position, p.per_monitor);
        let monitors = desktop::monitors();
        self.settings.monitor_wallpapers.clear();
        self.settings.default_wallpaper = Some(items[at as usize].clone());
        if each && monitors.len() > 1 {
            for (i, m) in monitors.into_iter().enumerate() {
                self.settings.monitor_wallpapers.insert(m.name, items[(at as usize + i) % items.len()].clone());
            }
        }
        self.settings.save();
        if sync {
            self.changed();
            self.playlist_timer();
        }
    }
    fn playlist_timer(&self) {
        let p = &self.settings.playlist;
        timer(PLAYLIST, (p.enabled && p.interval > 0 && self.playlist().len() > 1).then_some(p.interval as u64 * 60_000));
    }
    pub fn set_playlist(&mut self, o: &Value) {
        let p = &mut self.settings.playlist;
        let was = p.enabled;
        if let Some(l) = o["items"].as_array() {
            let mut seen = HashSet::new();
            p.items = l.iter().filter_map(Value::as_str).filter(|i| !i.is_empty() && seen.insert(*i)).map(str::to_string).collect();
        }
        p.enabled = o["enabled"].as_bool().unwrap_or(p.enabled);
        p.interval = o["interval"].as_i64().unwrap_or(p.interval).max(0);
        p.shuffle = o["shuffle"].as_bool().unwrap_or(p.shuffle);
        p.per_monitor = o["perMonitor"].as_bool().unwrap_or(p.per_monitor);
        let begins = p.enabled && !was;
        if begins && self.settings.day_night.enabled {
            // Only one of both can choose the wallpaper
            self.settings.day_night.enabled = false;
            timer(DAY_NIGHT, None);
            self.post_state(None);
        }
        self.settings.save();
        if begins && !self.playlist().is_empty() { self.playlist_step(0, true) } else { self.playlist_timer() }
    }

    /// Through the playlist if it has at least two entries, otherwise through the whole library in the order of the gallery
    pub fn next(&mut self, dir: i64) {
        const ORDER: [&str; 17] = [
            "Aufwendig (3D)", "Spiele", "Zeichnungen", "Landschaften", "Gemütlich", "Japan", "Stadt & Sci-Fi", "Natur", "Terminal", "Festlich", "Live & Interaktiv",
            "Maus-Interaktiv", "Animationen", "Community", "Eigene Videos", "Eigene Fotos", "Eigene",
        ];
        if self.playlist().len() > 1 {
            return self.playlist_step(dir, true);
        }
        let mut list: Vec<(usize, String, String, &str)> = self
            .library
            .items
            .iter()
            .map(|w| {
                let c = if w.category().is_empty() { "Eigene" } else { w.category() };
                (ORDER.iter().position(|o| *o == c).unwrap_or(100), c.to_string(), w.local_name(loc::lang()).to_lowercase(), w.id.as_str())
            })
            .collect();
        list.sort();
        let n = list.len() as i64;
        if n == 0 {
            return;
        }
        let now = self.settings.default_wallpaper.clone().or_else(|| desktop::monitors().iter().find_map(|m| self.settings.wallpaper_for(&m.name).map(str::to_string)));
        let i = match list.iter().position(|l| Some(l.3) == now.as_deref()) {
            Some(i) => (i as i64 + dir).rem_euclid(n),
            None if dir > 0 => 0,
            None => n - 1,
        };
        let id = list[i as usize].3.to_string();
        self.apply(&id, None, Some("all"));
    }

    // ------------------------------------------------------------ Shortcuts

    pub fn apply_hotkeys(&mut self) {
        self.hotkeys.apply(self.hwnd, &self.settings.hotkeys, self.settings.hotkeys_enabled);
    }
    /// All shortcuts are off while the gallery records a new one.
    pub fn record_hotkey(&mut self, on: bool) {
        if on {
            self.hotkeys.apply(self.hwnd, &Default::default(), false);
        } else {
            self.apply_hotkeys();
            self.post_hotkeys();
        }
    }
    pub fn set_hotkey(&mut self, action: &str, combo: &str) {
        self.settings.hotkeys.insert(action.into(), combo.trim().into());
        self.settings.save();
        self.apply_hotkeys();
        self.post_hotkeys();
    }
    pub fn reset_hotkeys(&mut self) {
        self.settings.hotkeys = settings::default_hotkeys();
        self.settings.save();
        self.apply_hotkeys();
        self.post_hotkeys();
    }
    fn hotkey(&mut self, id: usize) {
        match self.hotkeys.action(id).as_deref() {
            Some("next") => self.next(1),
            Some("prev") => self.next(-1),
            Some("pause") => self.set_paused(!self.settings.paused),
            Some("gallery") => self.show_gallery(),
            Some("lockscreen") => self.set_lock_screen(true),
            Some("pomodoro") => self.pomodoro("toggle"),
            _ => {}
        }
    }
    /// Shortcut for the menu, only if it works
    fn hotkey_text(&self, action: &str) -> String {
        match self.settings.hotkeys.get(action) {
            Some(c) if self.hotkeys.status.get(action) == Some(&true) => format!("\t{}", if loc::lang() == "de" { c.replace("Ctrl", "Strg") } else { c.clone() }),
            _ => String::new(),
        }
    }

    // ------------------------------------------------------------ Lock screen

    fn schedule_lock_screen(&self) {
        // The new wallpaper needs a moment until there is something to see
        timer(LOCK, self.settings.lock_screen_auto.then_some(6000));
    }
    /// Uses the current picture of the primary monitor for the lock screen.
    pub fn set_lock_screen(&mut self, manual: bool) {
        if self.lock_busy || self.exiting {
            return;
        }
        let Some(h) = self.hosts.iter().filter(|h| h.loaded).max_by_key(|h| h.primary) else {
            if manual {
                self.notify(&loc::get("lockNoWallpaper"));
            }
            return;
        };
        self.lock_busy = true;
        h.send(Command::Capture(Box::new(move |p| {
            std::thread::spawn(move || {
                let r = p.ok_or("no picture".to_string()).and_then(|p| system::set_lock_screen(p));
                later(move |a| {
                    a.lock_busy = false;
                    match r {
                        Ok(()) if manual => a.notify(&loc::get("lockDone")),
                        Ok(()) => {}
                        Err(e) => {
                            crate::log(&format!("lock screen: {e}"));
                            if manual {
                                a.notify(&(loc::get("lockFailed") + &e));
                            }
                        }
                    }
                });
            });
        })));
    }

    // ------------------------------------------------------------ Gallery

    pub fn show_gallery(&mut self) {
        if self.exiting {
            return;
        }
        match &self.gallery {
            Some(g) => g.show(),
            None => self.gallery = Gallery::open(self.settings.theme.clone()).inspect_err(|e| crate::log(&format!("gallery: {e}"))).ok(),
        }
    }
    /// The window of the gallery is gone, and with it the browser.
    pub fn gallery_closed(&mut self) {
        self.gallery = None;
        timer(PERF, None);
        timer(TRIM, Some(3000));
    }

    pub fn post(&self, v: Value) {
        if let Some(g) = &self.gallery {
            g.post(&v);
        }
    }
    pub fn toast(&self, text: &str) {
        self.post(json!({"type": "toast", "text": text}));
    }
    /// A short message: in the gallery if it is open, otherwise next to the clock
    pub fn notify(&self, text: &str) {
        if self.gallery.as_ref().is_some_and(Gallery::visible) { self.toast(text) } else { self.tray.balloon(text, false) }
    }
    pub fn post_state(&self, select: Option<&str>) {
        if self.gallery.is_some() {
            self.post(self.state(select));
        }
    }
    fn post_status(&self) {
        if self.gallery.is_some() {
            self.post(json!({"type": "status", "monitors": self.monitors_json(), "paused": self.settings.paused, "span": self.settings.span}));
        }
    }
    fn notify_status(&mut self) {
        let mut names: Vec<String> = Vec::new();
        for m in desktop::monitors() {
            if let Some(w) = self.library.find(self.settings.wallpaper_for(&m.name)) {
                let n = w.local_name(loc::lang());
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        let text = match names.is_empty() {
            true => "AsciiLive".into(),
            false => format!("AsciiLive – {}{}", names.join(", "), if self.settings.paused { format!(" ({})", loc::get("paused")) } else { String::new() }),
        };
        self.tray.set_text(text);
        self.post_status();
    }
    fn post_hotkeys(&self) {
        self.post(json!({"type": "hotkeys", "hotkeys": self.hotkeys_json(), "hotkeyStatus": self.hotkeys.status, "hotkeysEnabled": self.settings.hotkeys_enabled}));
    }
    fn hotkeys_json(&self) -> Value {
        settings::HOTKEYS.iter().map(|(k, d)| (k.to_string(), json!(self.settings.hotkeys.get(*k).map_or(*d, |c| c.as_str())))).collect::<serde_json::Map<_, _>>().into()
    }

    fn monitors_json(&self) -> Value {
        monitors()
            .into_iter()
            .map(|(m, label)| {
                json!({
                    "id": m.name, "label": label, "primary": m.primary, "x": m.area.x, "y": m.area.y, "w": m.area.w, "h": m.area.h,
                    "wallpaper": self.library.find(self.settings.wallpaper_for(&m.name)).map(|w| &w.id),
                    "paused": self.settings.paused || self.hidden.contains(&m.name),
                })
            })
            .collect()
    }

    /// Everything the gallery shows
    pub fn state(&self, select: Option<&str>) -> Value {
        let s = &self.settings;
        let list: Vec<Value> = self.library.items.iter().map(|w| json!({"id": w.id, "source": w.source.name(), "url": w.url, "manifest": w.manifest, "values": s.values(&w.id)})).collect();
        json!({
            "type": "state",
            "wallpapers": list,
            "monitors": self.monitors_json(),
            "paused": s.paused,
            "span": s.span,
            "select": select,
            "version": env!("CARGO_PKG_VERSION"),
            "lang": loc::lang(),
            "settings": {
                "autostart": system::autostart(),
                "pauseOnFullscreen": s.pause_on_fullscreen,
                "pauseWhenCovered": s.pause_when_covered,
                "pauseOnBattery": s.pause_on_battery,
                "performance": s.performance,
                "language": s.language,
                "theme": s.theme,
                "checkUpdates": s.check_updates,
                "embedMode": s.embed_mode.name(),
                "hotkeysEnabled": s.hotkeys_enabled,
                "lockScreenAuto": s.lock_screen_auto,
                "colorTheme": s.color_theme,
                "pet": s.pet,
                "userNetwork": s.user_network,
                "saverOn": crate::saver::enabled(),
                "saverMinutes": crate::saver::minutes().to_string(),
                "saverWallpaper": s.saver_wallpaper,
            },
            "store": false,
            "accent": win::accent(),
            "loc": s.location(),
            "dayNight": s.day_night,
            "hotkeys": self.hotkeys_json(),
            "hotkeyStatus": self.hotkeys.status,
            "playlist": {"enabled": s.playlist.enabled, "items": self.playlist(), "interval": s.playlist.interval, "shuffle": s.playlist.shuffle, "perMonitor": s.playlist.per_monitor},
        })
    }

    /// Only measured while the settings of the gallery are open
    pub fn watch_perf(&mut self, on: bool) {
        timer(PERF, on.then_some(1000));
        if on {
            self.perf.read();
            self.pump_perf();
        }
    }
    fn pump_perf(&mut self) {
        let s = self.perf.read();
        let r = |v: f64| stats::round(v, 1);
        const MB: f64 = 1048576.0;
        self.post(json!({
            "type": "perf",
            "cpu": r(s.app_cpu + s.web_cpu), "appCpu": r(s.app_cpu), "webCpu": r(s.web_cpu),
            "ram": r((s.app_ram + s.web_ram) / MB), "appRam": r(s.app_ram / MB), "webRam": r(s.web_ram / MB),
            "procs": s.processes, "running": self.hosts.iter().filter(|h| !h.paused).count(), "total": self.hosts.len(), "fps": self.settings.fps(),
        }));
    }

    // ------------------------------------------------------------ Menu

    pub fn menu(&self) -> Menu {
        let mut m = Menu::default();
        let monitors = monitors();
        let active = monitors.iter().any(|m| self.settings.wallpaper_for(&m.0.name).is_some());
        let paused = self.settings.paused;
        m.entry(loc::get("openGallery"), true, false, |a| a.show_gallery());
        m.entry(loc::get(if paused { "resume" } else { "pause" }) + &self.hotkey_text("pause"), active, false, move |a| a.set_paused(!paused));
        m.entry(loc::get("nextWallpaper") + &self.hotkey_text("next"), !self.library.items.is_empty(), false, |a| a.next(1));
        if !self.settings.playlist.items.is_empty() {
            let on = self.settings.playlist.enabled;
            m.entry(loc::get("playlist"), true, on, move |a| {
                a.set_playlist(&json!({"enabled": !on}));
                a.post_state(None);
            });
        }
        if self.pomodoro.started() || self.pomodoro_wallpaper().is_some() {
            m.entry(loc::get(if self.pomodoro.running() { "pomodoroPause" } else { "pomodoroStart" }) + &self.hotkey_text("pomodoro"), true, false, |a| a.pomodoro("toggle"));
            if self.pomodoro.started() {
                m.entry(loc::get("pomodoroReset"), true, false, |a| a.pomodoro("reset"));
            }
        }
        if monitors.len() < 2 {
            m.sub(loc::get("wallpaper"), self.wallpaper_menu("all"));
        } else {
            m.sub(loc::get("allMonitors"), self.wallpaper_menu("all"));
            m.sub(loc::get("spanMonitors"), self.wallpaper_menu("span"));
            for (x, label) in &monitors {
                m.sub(if x.primary { format!("{label} ({})", loc::get("primary")) } else { label.clone() }, self.wallpaper_menu(&x.name));
            }
        }
        m.entry(loc::get("setLockScreen") + &self.hotkey_text("lockscreen"), !self.hosts.is_empty(), false, |a| a.set_lock_screen(true));
        m.entry(loc::get("reembed"), true, false, |a| {
            a.broken.clear();
            a.attempts = 0;
            a.sync(true);
        });
        m.entry(loc::get("checkUpdates"), true, false, |a| updates::check(a, true));
        m.line();
        m.entry(loc::get("exit"), true, false, |a| a.exit());
        m
    }
    fn wallpaper_menu(&self, monitor: &str) -> Menu {
        let s = &self.settings;
        let now = match monitor {
            "span" => s.default_wallpaper.as_deref().filter(|_| s.span),
            _ if s.span => None,
            "all" => s.default_wallpaper.as_deref(),
            m => s.wallpaper_for(m),
        };
        let mut list: Vec<&Wallpaper> = self.library.items.iter().collect();
        list.sort_by_key(|w| (w.category().to_string(), w.name().to_lowercase()));
        let mut m = Menu::default();
        let mut last = None;
        for w in list {
            if last.is_some_and(|c| c != w.category()) {
                m.line();
            }
            last = Some(w.category());
            let (id, monitor) = (w.id.clone(), monitor.to_string());
            m.entry(w.local_name(loc::lang()), true, now == Some(&w.id), move |a| a.apply(&id, None, Some(&monitor)));
        }
        if last.is_some() {
            m.line();
        }
        let monitor = monitor.to_string();
        m.entry(loc::get("off"), true, now.is_none(), move |a| a.stop(Some(&monitor)));
        m
    }

    pub fn exit(&mut self) {
        if std::mem::replace(&mut self.exiting, true) {
            return;
        }
        self.settings.save();
        self.gallery = None;
        (self.audio, self.media, self.system) = (None, None, None);
        self.close_all();
        desktop::refresh(self.target.as_ref());
        // The last window ends the program. A script that hangs must not keep it open.
        if self.closing.is_empty() {
            unsafe { PostQuitMessage(0) };
        }
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(3));
            free(|| unsafe { PostQuitMessage(0) });
        });
    }
}

/// 0 to n - 1
pub fn random(n: u32) -> u32 {
    use std::hash::{BuildHasher, RandomState};
    if n == 0 { 0 } else { (RandomState::new().hash_one(0) % n as u64) as u32 }
}
