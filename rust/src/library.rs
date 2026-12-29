//! Finds wallpapers: folders with a wallpaper.json next to the program, in the user's documents and from the community.

use crate::settings::{self, Values};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const BUILTIN_HOST: &str = "builtin.asciilive.example";
pub const USER_HOST: &str = "user.asciilive.example";
pub const MEDIA_HOST: &str = "media.asciilive.example";
pub const COMMUNITY_HOST: &str = "community.asciilive.example";
pub const UI_HOST: &str = "ui.asciilive.example";

pub fn builtin_dir() -> PathBuf {
    crate::base_dir().join("wallpapers")
}
pub fn ui_dir() -> PathBuf {
    crate::base_dir().join("ui")
}
pub fn user_dir() -> PathBuf {
    settings::documents().join("wallpapers")
}
pub fn community_dir() -> PathBuf {
    settings::documents().join("community")
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Builtin,
    User,
    Community,
}
impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::User => "user",
            Self::Community => "community",
        }
    }
    fn host(self) -> &'static str {
        match self {
            Self::Builtin => BUILTIN_HOST,
            Self::User => USER_HOST,
            Self::Community => COMMUNITY_HOST,
        }
    }
}

#[derive(Clone)]
pub struct Wallpaper {
    /// `builtin/matrix`
    pub id: String,
    pub source: Source,
    pub folder: PathBuf,
    /// `https://builtin.asciilive.example/matrix/index.html`
    pub url: String,
    pub manifest: Value,
}

impl Wallpaper {
    pub fn name(&self) -> String {
        self.manifest["name"].as_str().map_or_else(|| self.id.split('/').next_back().unwrap_or("").into(), str::to_string)
    }
    /// Name in a language, English if there is none, German as the last way out
    pub fn local_name(&self, lang: &str) -> String {
        let t = |l: &str| self.manifest["i18n"][l]["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string);
        (lang != "de").then(|| t(lang).or_else(|| t("en"))).flatten().unwrap_or_else(|| self.name())
    }
    pub fn category(&self) -> &str {
        self.manifest["category"].as_str().unwrap_or("")
    }
    fn flag(&self, key: &str) -> bool {
        self.manifest[key].as_bool().unwrap_or(false)
    }
    pub fn uses_mouse(&self) -> bool {
        self.flag("mouse")
    }
    pub fn is_game(&self) -> bool {
        self.flag("game")
    }
    /// Is the tile that a data source belongs to (`mediaTile`, `systemTile` …) part of the layout?
    pub fn has_tile(&self, key: &str, values: &Values) -> bool {
        let (Some(tile), Some(layout)) = (self.manifest[key].as_str(), values.get("layout").and_then(Value::as_str)) else { return false };
        !tile.is_empty() && layout.contains(&format!("\"type\":\"{tile}\""))
    }
    pub fn uses_audio(&self, values: &Values) -> bool {
        self.flag("audio") || self.has_tile("audioTile", values)
    }

    /// Address with all settings of the page
    pub fn build_url(&self, values: &Values, o: &UrlOptions) -> String {
        let mut q = Vec::new();
        if !values.is_empty() {
            q.push(format!("p={}", escape(&Value::Object(values.clone()).to_string())));
        }
        if o.fps > 0 {
            q.push(format!("fpsMax={}", o.fps));
        }
        for (k, v) in [("lang", o.lang), ("theme", o.theme)] {
            if !v.is_empty() {
                q.push(format!("{k}={}", escape(v)));
            }
        }
        if let Some(l) = o.location.filter(|_| wants_location(values)) {
            q.push(format!("loc={}", escape(l)));
        }
        if !o.pet.is_empty() {
            q.push(format!("pet={}&petFloor={}", escape(o.pet), o.pet_floor));
        }
        if q.is_empty() { self.url.clone() } else { format!("{}?{}", self.url, q.join("&")) }
    }
}

#[derive(Default)]
pub struct UrlOptions<'a> {
    pub fps: u32,
    pub lang: &'a str,
    pub theme: &'a str,
    pub location: Option<&'a str>,
    pub pet: &'a str,
    pub pet_floor: i32,
}

/// Did the user ask for the automatic location in this wallpaper or in one of its weather tiles?
pub fn wants_location(values: &Values) -> bool {
    values.get("autoPlace").and_then(Value::as_bool) == Some(true) || values.get("layout").and_then(Value::as_str).is_some_and(|l| l.contains("\"autoPlace\":true"))
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}") }
    }
    out
}

#[derive(Default)]
pub struct Library {
    pub items: Vec<Wallpaper>,
}

impl Library {
    pub fn find(&self, id: Option<&str>) -> Option<&Wallpaper> {
        self.items.iter().find(|w| Some(w.id.as_str()) == id)
    }

    pub fn scan(&mut self) {
        prepare_user_dir();
        self.items.clear();
        for (dir, source) in [(builtin_dir(), Source::Builtin), (user_dir(), Source::User), (community_dir(), Source::Community)] {
            self.items.extend(scan(&dir, source));
        }
    }
}

fn scan(dir: &Path, source: Source) -> Vec<Wallpaper> {
    let mut names: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('_')).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
        .into_iter()
        .filter_map(|name| {
            let folder = dir.join(&name);
            let manifest = read_json(&folder.join("wallpaper.json"))?;
            if !manifest.is_object() || manifest["hidden"].as_bool() == Some(true) {
                return None;
            }
            let url = format!("https://{}/{}/{}", source.host(), escape(&name), manifest["entry"].as_str().unwrap_or("index.html"));
            Some(Wallpaper { id: format!("{}/{name}", source.name()), source, folder, url, manifest })
        })
        .collect()
}

/// JSON as people write it: with comments and commas at the end
pub fn read_json(path: &Path) -> Option<Value> {
    let t = std::fs::read_to_string(path).ok()?;
    let r = serde_json::from_str(t.trim_start_matches('\u{feff}')).or_else(|_| serde_json::from_str(&strict(&t)));
    r.inspect_err(|e| crate::log(&format!("{}: {e}", path.display()))).ok()
}

/// Removes comments and commas before a closing bracket
fn strict(t: &str) -> String {
    let (c, mut out, mut i): (Vec<char>, _, _) = (t.trim_start_matches('\u{feff}').chars().collect(), String::with_capacity(t.len()), 0);
    while i < c.len() {
        match c[i] {
            '"' => {
                let from = i;
                i += 1;
                while i < c.len() && c[i] != '"' {
                    i += if c[i] == '\\' { 2 } else { 1 };
                }
                i = (i + 1).min(c.len());
                out.extend(&c[from..i]);
            }
            '/' if c.get(i + 1) == Some(&'/') => i += c[i..].iter().take_while(|c| **c != '\n').count(),
            '/' if c.get(i + 1) == Some(&'*') => i = (i + 2..c.len()).find(|j| c[*j] == '*' && c.get(j + 1) == Some(&'/')).map_or(c.len(), |j| j + 2),
            ch => {
                if matches!(ch, '}' | ']') && out.trim_end().ends_with(',') {
                    out.truncate(out.trim_end().len() - 1);
                }
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

const README: &str = include_str!("../assets/user-readme.txt");

/// Creates the folder for own wallpapers with a copy of the shared scripts, so that `../_shared/ascii.js` works there too.
fn prepare_user_dir() {
    let (src, dst) = (builtin_dir().join("_shared"), user_dir().join("_shared"));
    let copy = || -> std::io::Result<()> {
        std::fs::create_dir_all(&dst)?;
        for e in std::fs::read_dir(&src)?.flatten().filter(|e| e.path().is_file()) {
            let to = dst.join(e.file_name());
            // Unchanged files are left alone, that keeps the start quick
            let same = |a: &std::fs::Metadata, b: &std::fs::Metadata| a.len() == b.len() && a.modified().ok() == b.modified().ok();
            if !matches!((&e.metadata(), &to.metadata()), (Ok(a), Ok(b)) if same(a, b)) {
                std::fs::copy(e.path(), to)?;
            }
        }
        let readme = user_dir().join("README.txt");
        if !readme.exists() {
            std::fs::write(readme, README.replace("\r\n", "\n").replace('\n', "\r\n"))?;
        }
        Ok(())
    };
    if let Err(e) = copy() {
        crate::log(&format!("{}: {e}", dst.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_bundled_ones() {
        let l = scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../wallpapers"), Source::Builtin);
        assert!(l.len() > 100);
        let m = l.iter().find(|w| w.id == "builtin/matrix").unwrap();
        assert_eq!(m.url, "https://builtin.asciilive.example/matrix/index.html");
        assert!(!m.local_name("en").is_empty());
        let v: Values = serde_json::from_str(r#"{"a":"ä b"}"#).unwrap();
        let o = UrlOptions { fps: 24, lang: "en", theme: "#ff0000", location: Some("1.0,2.0"), pet: "cat-orange", pet_floor: 48 };
        assert_eq!(m.build_url(&v, &o), "https://builtin.asciilive.example/matrix/index.html?p=%7B%22a%22%3A%22%C3%A4%20b%22%7D&fpsMax=24&lang=en&theme=%23ff0000&pet=cat-orange&petFloor=48");
    }

    #[test]
    fn json_with_comments() {
        assert_eq!(strict("{\"a\": \"// no\", /* x */ \"b\": [1, 2,], // y\n}"), "{\"a\": \"// no\",  \"b\": [1, 2] }".replace("] }", "]}").replace("  \"b\"", "  \"b\""));
    }
}
