//! Texts of the app (tray menu, dialogs, messages) in all languages. The gallery and the wallpapers bring their own.
//!
//! assets/texts.json is made from the C# version by tools/texts.py.

use std::collections::HashMap;
use std::sync::RwLock;
use windows::Win32::Globalization::GetUserDefaultUILanguage;

const TEXTS: &str = include_str!("../assets/texts.json");
const LANGUAGES: [&str; 13] = ["de", "en", "tr", "es", "fr", "it", "pt", "nl", "pl", "ru", "ja", "ko", "zh"];

struct Current {
    lang: &'static str,
    texts: HashMap<String, String>,
}
static CURRENT: RwLock<Option<Current>> = RwLock::new(None);

/// `auto` is the language of Windows. Everything unknown becomes English.
pub fn set(setting: &str) {
    let code = if setting.is_empty() || setting == "auto" { system() } else { setting };
    let lang = LANGUAGES.into_iter().find(|l| *l == code).unwrap_or("en");
    // Only one language stays in memory
    let mut all: HashMap<String, HashMap<String, String>> = serde_json::from_str(TEXTS).unwrap_or_default();
    let mut texts = all.remove("en").unwrap_or_default();
    texts.extend(all.remove(lang).unwrap_or_default());
    *CURRENT.write().unwrap() = Some(Current { lang, texts });
}

/// Language of Windows by the primary part of its number
fn system() -> &'static str {
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x07 => "de",
        0x1f => "tr",
        0x0a => "es",
        0x0c => "fr",
        0x10 => "it",
        0x16 => "pt",
        0x13 => "nl",
        0x15 => "pl",
        0x19 => "ru",
        0x11 => "ja",
        0x12 => "ko",
        0x04 => "zh",
        _ => "en",
    }
}

pub fn lang() -> &'static str {
    CURRENT.read().unwrap().as_ref().map_or("en", |c| c.lang)
}
pub fn get(key: &str) -> String {
    CURRENT.read().unwrap().as_ref().and_then(|c| c.texts.get(key).cloned()).unwrap_or_else(|| key.into())
}
/// Text with `{0}`, `{1}` filled in
pub fn fill(key: &str, args: &[&str]) -> String {
    args.iter().enumerate().fold(get(key), |t, (i, a)| t.replace(&format!("{{{i}}}"), a))
}

#[cfg(test)]
#[test]
fn every_language_has_every_text() {
    let all: HashMap<String, HashMap<String, String>> = serde_json::from_str(TEXTS).unwrap();
    for l in LANGUAGES {
        for (k, t) in &all["en"] {
            let own = &all[l][k];
            assert!(!own.is_empty(), "{l} {k}");
            assert_eq!(own.contains("{0}"), t.contains("{0}"), "{l} {k}");
        }
    }
}
