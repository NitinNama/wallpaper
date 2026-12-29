//! The desktop of Windows: monitors, the place behind the icons, what covers it, and the mouse over it.

use crate::settings::EmbedMode;
use std::collections::HashSet;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    fn from(r: RECT) -> Rect {
        Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    fn covers(&self, o: &Rect) -> bool {
        self.x <= o.x && self.y <= o.y && self.right() >= o.right() && self.bottom() >= o.bottom()
    }
    fn touches(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

// ---------------------------------------------------------------- Monitors

#[derive(Clone, PartialEq, Debug)]
pub struct Monitor {
    /// `\\.\DISPLAY1`
    pub name: String,
    pub area: Rect,
    /// Without the taskbar
    pub work: Rect,
    pub primary: bool,
}

/// All monitors from left to right
pub fn monitors() -> Vec<Monitor> {
    extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            if GetMonitorInfoW(m, &mut i as *mut _ as _).as_bool() {
                let list = &mut *(list.0 as *mut Vec<Monitor>);
                list.push(Monitor { name: crate::win::text(&i.szDevice), area: Rect::from(i.monitorInfo.rcMonitor), work: Rect::from(i.monitorInfo.rcWork), primary: i.monitorInfo.dwFlags & 1 != 0 });
            }
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe { _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize)) };
    list.sort_by_key(|m| (m.area.x, m.area.y));
    list
}

/// The rectangle around all monitors
pub fn whole_desktop() -> Rect {
    unsafe { Rect { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN), w: GetSystemMetrics(SM_CXVIRTUALSCREEN), h: GetSystemMetrics(SM_CYVIRTUALSCREEN) } }
}

// ---------------------------------------------------------------- Behind the icons

/// Where wallpaper windows are put.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Target {
    pub parent: HWND,
    pub after: HWND,
    pub layered: bool,
    /// Progman draws everything itself (Windows 11 24H2 and later)
    pub raised: bool,
}
unsafe impl Send for Target {}

fn child(parent: HWND, after: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(Some(parent), after, class, None) }.ok().filter(|h| !h.is_invalid())
}

/// Finds the place behind the desktop icons. Explorer creates it when it gets the undocumented message 0x052C.
///
/// ```text
///  Windows 10, Windows 11 up to 23H2        Windows 11 24H2 and later
///  WorkerW                                  Progman
///   └─ SHELLDLL_DefView (icons)              ├─ SHELLDLL_DefView (icons)
///  WorkerW   <- in here                      ├─ here, below the icons
///  Progman                                   └─ WorkerW
/// ```
pub fn find(mode: EmbedMode) -> Option<Target> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        for (a, b) in [(0xD, 1), (0, 0)] {
            SendMessageTimeoutW(progman, 0x052C, WPARAM(a), LPARAM(b), SMTO_NORMAL, 1000, None);
        }
        let icons = child(progman, None, w!("SHELLDLL_DefView"));
        let raised = icons.is_some() && child(progman, None, w!("WorkerW")).is_some();
        let wants = matches!(mode, EmbedMode::Raised | EmbedMode::RaisedLayered) || (mode == EmbedMode::Auto && raised);
        if let Some(after) = icons.filter(|_| wants) {
            return Some(Target { parent: progman, after, layered: mode == EmbedMode::RaisedLayered || bare(progman), raised: true });
        }
        // The WorkerW that follows the window with the icons
        extern "system" fn look(top: HWND, found: LPARAM) -> BOOL {
            unsafe {
                if child(top, None, w!("SHELLDLL_DefView")).is_some() {
                    if let Ok(w) = FindWindowExW(None, Some(top), w!("WorkerW"), None) {
                        *(found.0 as *mut HWND) = w;
                    }
                }
            }
            true.into()
        }
        let mut worker = HWND::default();
        _ = EnumWindows(Some(look), LPARAM(&mut worker as *mut _ as isize));
        Some(match icons {
            _ if !worker.is_invalid() => Target { parent: worker, after: HWND_TOP, layered: false, raised: false },
            Some(after) => Target { parent: progman, after, layered: bare(progman), raised: true },
            None => Target { parent: progman, after: HWND_BOTTOM, layered: bare(progman), raised: false },
        })
    }
}

/// Has a window no picture of its own? Then nothing that its children draw with GDI is shown, unless they are layered and so have
/// their own. The desktop of Windows 11 24H2 is like that.
fn bare(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0 }
}

/// Makes a window a child of the desktop and puts it on the given place of the screen.
pub fn attach(h: HWND, t: &Target, area: Rect) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32 & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0;
        SetWindowLongPtrW(h, GWL_STYLE, (style | (WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN).0) as isize);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & !WS_EX_APPWINDOW.0;
        SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 | if t.layered { WS_EX_LAYERED.0 } else { 0 }) as isize);
        if t.layered {
            _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        }
        _ = SetParent(h, Some(t.parent));
        place(h, t, area);
        GetParent(h).is_ok_and(|p| p == t.parent)
    }
}

pub fn place(h: HWND, t: &Target, area: Rect) {
    unsafe {
        // From the screen to the parent, whose corner is not at 0,0 with several monitors
        let mut p = [POINT { x: area.x, y: area.y }];
        MapWindowPoints(None, Some(t.parent), &mut p);
        _ = SetWindowPos(h, Some(t.after), p[0].x, p[0].y, area.w, area.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
    }
}

/// Explorer may restart and take the parent with it.
pub fn alive(h: HWND, t: &Target) -> bool {
    unsafe { IsWindow(Some(t.parent)).as_bool() && IsWindow(Some(h)).as_bool() && GetParent(h).is_ok_and(|p| p == t.parent) }
}

/// Has the picture of Windows moved in front of the wallpaper? Explorer puts it right below the icons each time it changes.
pub fn covered_by_windows(h: HWND, t: &Target) -> bool {
    unsafe {
        let mut above = GetWindow(h, GW_HWNDPREV);
        while let Ok(w) = above {
            if w == t.after {
                return false;
            }
            if crate::win::class_name(w) == "WorkerW" {
                return t.raised;
            }
            above = GetWindow(w, GW_HWNDPREV);
        }
        false
    }
}

/// Sets the picture of Windows again, otherwise the last frame may stay on the desktop. Where the desktop has no picture of its own
/// nothing can stay, and there it would only hide the wallpapers of other programs.
pub fn refresh(t: Option<&Target>) {
    if t.is_none_or(|t| t.layered) {
        return;
    }
    unsafe {
        let mut path = [0u16; 1024];
        if SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, Some(path.as_mut_ptr() as _), Default::default()).is_ok() {
            _ = SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(path.as_mut_ptr() as _), SPIF_SENDCHANGE);
        }
    }
}

// ---------------------------------------------------------------- Visibility

/// When wallpapers rest
#[derive(Clone, Copy)]
pub struct Rest {
    pub fullscreen: bool,
    pub covered: bool,
    pub battery: bool,
}

/// Names of the monitors whose desktop cannot be seen: something runs in full screen, or windows cover (almost) all of it.
pub fn hidden_monitors(o: Rest) -> HashSet<String> {
    let all = monitors();
    let mut power = SYSTEM_POWER_STATUS::default();
    if o.battery && unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.ACLineStatus == 0 {
        return all.into_iter().map(|m| m.name).collect();
    }
    if !o.fullscreen && !o.covered {
        return HashSet::new();
    }
    let windows = windows();
    all.into_iter().filter(|m| (o.fullscreen && windows.iter().any(|w| w.covers(&m.area))) || (o.covered && covered(&m.work, &windows))).map(|m| m.name).collect()
}

/// Looks at a grid of points; 96 % of them must lie under windows.
fn covered(area: &Rect, windows: &[Rect]) -> bool {
    const X: i32 = 32;
    const Y: i32 = 18;
    let near: Vec<&Rect> = windows.iter().filter(|w| w.touches(area)).collect();
    let hits = (0..X * Y).filter(|i| {
        let (px, py) = (area.x + (i % X * 2 + 1) * area.w / (2 * X), area.y + (i / X * 2 + 1) * area.h / (2 * Y));
        near.iter().any(|w| w.has(px, py))
    });
    !near.is_empty() && hits.count() as i32 * 100 >= X * Y * 96
}

/// Visible, real windows of other programs
fn windows() -> Vec<Rect> {
    const IGNORED: [&str; 12] = [
        "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow",
        "TopLevelWindowForOverflowXamlIsland", "ForegroundStaging", "MultitaskingViewFrame", "TaskListThumbnailWnd", "Shell_InputSwitchTopLevelWindow",
    ];
    extern "system" fn add(h: HWND, list: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || h == GetShellWindow() {
                return true.into();
            }
            // Windows on other virtual desktops are "cloaked"
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4).is_ok() && cloaked != 0 {
                return true.into();
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
            // Overlays of games and small tool windows do not count
            if pid == GetCurrentProcessId() || ex.contains(WS_EX_TRANSPARENT) || (ex.contains(WS_EX_TOOLWINDOW) && !ex.contains(WS_EX_APPWINDOW)) || IGNORED.contains(&crate::win::class_name(h).as_str()) {
                return true.into();
            }
            let mut r = RECT::default();
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() {
                _ = GetWindowRect(h, &mut r);
            }
            let r = Rect::from(r);
            if r.w >= 50 && r.h >= 50 {
                (*(list.0 as *mut Vec<Rect>)).push(r);
            }
        }
        true.into()
    }
    let mut list = Vec::new();
    unsafe { _ = EnumWindows(Some(add), LPARAM(&mut list as *mut _ as isize)) };
    list
}

// ---------------------------------------------------------------- Mouse

/// Windows behind the icons get no mouse messages, so the position is asked for, but only while a wallpaper wants it. There is no hook.
#[derive(Default)]
pub struct Mouse {
    was_down: bool,
}
#[derive(Clone, Copy, Default)]
pub struct MouseState {
    pub x: i32,
    pub y: i32,
    /// The desktop is visible at this place
    pub desktop: bool,
    pub down: bool,
    /// A click so short that it lay between two looks
    pub tapped: bool,
}
impl Mouse {
    pub fn read(&mut self) -> MouseState {
        unsafe {
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_err() {
                return MouseState::default();
            }
            let h = WindowFromPoint(p);
            let root = GetAncestor(h, GA_ROOT);
            let desktop = !h.is_invalid() && matches!(crate::win::class_name(if root.is_invalid() { h } else { root }).as_str(), "Progman" | "WorkerW");
            // Bit 15: held right now. Bit 0: pressed since the last look
            let key = GetAsyncKeyState(VK_LBUTTON.0 as i32);
            let down = desktop && key < 0;
            let tapped = desktop && !down && !self.was_down && key & 1 != 0;
            self.was_down = down;
            MouseState { x: p.x, y: p.y, desktop, down, tapped }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_area() {
        let a = Rect { x: -100, y: 0, w: 1920, h: 1040 };
        assert!(!covered(&a, &[]));
        assert!(covered(&a, &[Rect { x: -110, y: -5, w: 1000, h: 1100 }, Rect { x: 880, y: 0, w: 2000, h: 1040 }]));
        assert!(!covered(&a, &[Rect { x: -100, y: 0, w: 1700, h: 1040 }]));
    }

    #[test]
    fn there_is_one_primary_monitor() {
        assert_eq!(monitors().iter().filter(|m| m.primary).count(), 1);
    }
}
