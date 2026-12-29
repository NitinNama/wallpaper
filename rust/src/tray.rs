//! The icon next to the clock and its menu.

use crate::app::{self, App};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

/// Message the icon sends to the main window
pub const MESSAGE: u32 = WM_APP + 1;

pub struct Tray {
    hwnd: HWND,
    text: String,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        let t = Tray { hwnd, text: "AsciiLive".into() };
        t.add();
        t
    }
    fn data(&self) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: 1, uCallbackMessage: MESSAGE, hIcon: app::icon(true), ..Default::default() };
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        put(&mut d.szTip, &self.text);
        d
    }
    /// Also after Explorer was restarted
    pub fn add(&self) {
        let mut d = self.data();
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
                _ = Shell_NotifyIconW(NIM_MODIFY, &d);
            }
            _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        }
    }
    pub fn set_text(&mut self, text: String) {
        if self.text != text {
            self.text = text;
            let mut d = self.data();
            d.uFlags = NIF_TIP | NIF_SHOWTIP;
            unsafe { _ = Shell_NotifyIconW(NIM_MODIFY, &d) };
        }
    }
    pub fn balloon(&self, text: &str, warning: bool) {
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        put(&mut d.szInfoTitle, "AsciiLive");
        put(&mut d.szInfo, text);
        unsafe { _ = Shell_NotifyIconW(NIM_MODIFY, &d) };
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe { _ = Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }
}

/// Copies a text into a fixed field, cut between characters if it is too long
fn put(field: &mut [u16], text: &str) {
    field.fill(0);
    let mut n = 0;
    for c in text.chars() {
        let mut b = [0; 2];
        let c = c.encode_utf16(&mut b);
        if n + c.len() >= field.len() {
            break;
        }
        field[n..n + c.len()].copy_from_slice(c);
        n += c.len();
    }
}

type Action = Box<dyn FnOnce(&mut App) + Send>;

/// A menu that is described first and shown later, when nothing borrows the app any more.
#[derive(Default)]
pub struct Menu {
    items: Vec<Item>,
}
enum Item {
    Line,
    Entry { text: String, on: bool, checked: bool, bold: bool, action: Action },
    Sub(String, Menu),
}
impl Menu {
    pub fn line(&mut self) {
        self.items.push(Item::Line);
    }
    pub fn entry(&mut self, text: String, on: bool, checked: bool, action: impl FnOnce(&mut App) + Send + 'static) {
        let bold = self.items.is_empty();
        self.items.push(Item::Entry { text, on, checked, bold, action: Box::new(action) });
    }
    pub fn sub(&mut self, text: String, menu: Menu) {
        self.items.push(Item::Sub(text, menu));
    }

    fn build(self, main: bool, actions: &mut Vec<Option<Action>>) -> HMENU {
        unsafe {
            let m = CreatePopupMenu().unwrap_or_default();
            for i in self.items {
                // Ampersands would underline the next letter
                let name = |t: &str| HSTRING::from(t.replace('&', "&&"));
                match i {
                    Item::Line => _ = AppendMenuW(m, MF_SEPARATOR, 0, None),
                    Item::Sub(t, sub) => _ = AppendMenuW(m, MF_POPUP, sub.build(false, actions).0 as usize, &name(&t)),
                    Item::Entry { text, on, checked, bold, action } => {
                        actions.push(Some(action));
                        let flags = if on { MF_ENABLED } else { MF_GRAYED } | if checked { MF_CHECKED } else { MF_UNCHECKED };
                        _ = AppendMenuW(m, MF_STRING | flags, actions.len(), &name(&text));
                        if bold && main {
                            _ = SetMenuDefaultItem(m, actions.len() as u32, 0);
                        }
                    }
                }
            }
            m
        }
    }

    /// Shows the menu and waits for the choice. Must not run while the app is borrowed.
    pub fn show(self, hwnd: HWND, x: i32, y: i32) {
        let mut actions = Vec::new();
        let m = self.build(true, &mut actions);
        unsafe {
            // Without this the menu stays open when the user clicks somewhere else
            _ = SetForegroundWindow(hwnd);
            let chosen = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, None, hwnd, None).0;
            _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            _ = DestroyMenu(m);
            if let Some(a) = (chosen as usize).checked_sub(1).and_then(|i| actions.get_mut(i)?.take()) {
                app::later(a);
            }
        }
    }
}

/// The icon was chosen with the keyboard
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// A message of the icon
pub fn event(wp: WPARAM, lp: LPARAM) {
    match lp.0 as u32 & 0xffff {
        NIN_SELECT | NIN_KEYSELECT => app::later(|a| a.show_gallery()),
        WM_CONTEXTMENU => {
            let (x, y) = (wp.0 as i16 as i32, (wp.0 >> 16) as i16 as i32);
            app::later(move |a| {
                let (menu, hwnd) = (a.menu(), a.hwnd.0 as isize);
                app::free(move || menu.show(HWND(hwnd as _), x, y));
            });
        }
        _ => {}
    }
}

#[cfg(test)]
#[test]
fn long_texts_are_cut() {
    let mut f = [1u16; 4];
    put(&mut f, "ab😀");
    assert_eq!(f, [97, 98, 0, 0]);
}
