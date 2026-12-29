//! Keyboard shortcuts for the whole system. Combinations are stored as text with the key names of .NET, e.g. `Ctrl+Alt+Right`.

use std::collections::BTreeMap;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Default)]
pub struct Hotkeys {
    /// Actions by the number of their shortcut, which starts at 1
    actions: Vec<String>,
    /// Action and whether its shortcut works, false: taken by another program, or not valid
    pub status: BTreeMap<String, bool>,
}

impl Hotkeys {
    pub fn apply(&mut self, h: HWND, map: &BTreeMap<String, String>, enabled: bool) {
        for i in 1..=self.actions.len() {
            unsafe { _ = UnregisterHotKey(Some(h), i as i32) };
        }
        self.actions.clear();
        self.status.clear();
        for (action, combo) in map.iter().filter(|(_, c)| enabled && !c.trim().is_empty()) {
            let id = self.actions.len() as i32 + 1;
            let ok = parse(combo).is_some_and(|(mods, key)| unsafe { RegisterHotKey(Some(h), id, mods | MOD_NOREPEAT, key) }.is_ok());
            self.status.insert(action.clone(), ok);
            if ok {
                self.actions.push(action.clone());
            }
        }
    }
    pub fn action(&self, id: usize) -> Option<String> {
        self.actions.get(id.checked_sub(1)?).cloned()
    }
}

/// Modifiers and key code. At least one modifier is needed.
fn parse(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let (mut mods, mut key) = (HOT_KEY_MODIFIERS(0), None);
    for part in combo.split('+').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()) {
        match part.as_str() {
            "ctrl" | "control" | "strg" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "meta" => mods |= MOD_WIN,
            _ if key.is_some() => return None,
            k => key = Some(code(k)?),
        }
    }
    (mods.0 != 0).then_some((mods, key?))
}

fn code(k: &str) -> Option<u32> {
    let number = |p: &str| k.strip_prefix(p).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse::<u32>().ok());
    let b = k.as_bytes();
    if b.len() == 1 && b[0].is_ascii_lowercase() {
        return Some(b[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = number("numpad").filter(|n| *n < 10) {
        return Some(VK_NUMPAD0.0 as u32 + n);
    }
    if let Some(n) = number("d").filter(|n| *n < 10) {
        return Some(b'0' as u32 + n);
    }
    if let Some(n) = number("f").filter(|n| (1..=24).contains(n)) {
        return Some(VK_F1.0 as u32 + n - 1);
    }
    let v = match k {
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "pageup" | "prior" => VK_PRIOR,
        "pagedown" | "next" => VK_NEXT,
        "home" => VK_HOME,
        "end" => VK_END,
        "insert" => VK_INSERT,
        "delete" => VK_DELETE,
        "space" => VK_SPACE,
        "pause" => VK_PAUSE,
        "add" => VK_ADD,
        "subtract" => VK_SUBTRACT,
        "multiply" => VK_MULTIPLY,
        "divide" => VK_DIVIDE,
        "oemminus" => VK_OEM_MINUS,
        "oemplus" => VK_OEM_PLUS,
        "oemcomma" => VK_OEM_COMMA,
        "oemperiod" => VK_OEM_PERIOD,
        _ => return None,
    };
    Some(v.0 as u32)
}

#[cfg(test)]
#[test]
fn combinations() {
    assert_eq!(parse("Ctrl+Alt+Right"), Some((MOD_CONTROL | MOD_ALT, 0x27)));
    assert_eq!(parse("Win+D5"), Some((MOD_WIN, 0x35)));
    assert_eq!(parse("Shift+F12"), Some((MOD_SHIFT, 0x7B)));
    assert_eq!(parse("Ctrl+D"), Some((MOD_CONTROL, 0x44)));
    assert_eq!(parse("Right"), None);
    assert_eq!(parse("Ctrl+A+B"), None);
    assert_eq!(parse("Ctrl+Alt"), None);
}
