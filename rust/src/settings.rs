//! Settings in `%APPDATA%\AsciiLive\settings.json`. The file is the same as that of the .NET version, either program can use it.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::UI::Shell::{FOLDERID_Documents, FOLDERID_RoamingAppData};

pub type Values = Map<String, Value>;

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum EmbedMode {
    /// Look at the desktop and decide
    #[default]
    Auto,
    /// Windows 10 and Windows 11 up to 23H2: child of the WorkerW behind the icons
    Classic,
    /// Windows 11 24H2 and later: child of Progman, right below SHELLDLL_DefView
    Raised,
    RaisedLayered,
    /// Ordinary window for tests
    Window,
}
impl EmbedMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Classic => "classic",
            Self::Raised => "raised",
            Self::RaisedLayered => "raisedLayered",
            Self::Window => "window",
        }
    }
    pub fn from_name(s: &str) -> Self {
        [Self::Classic, Self::Raised, Self::RaisedLayered, Self::Window].into_iter().find(|m| m.name() == s).unwrap_or_default()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DayNight {
    pub enabled: bool,
    pub day: String,
    pub night: String,
    /// By sunrise and sunset instead of the clock
    pub by_sun: bool,
    /// `HH:mm`
    pub day_start: String,
    pub night_start: String,
}
impl Default for DayNight {
    fn default() -> Self {
        Self { enabled: false, day: "builtin/bergsee".into(), night: "builtin/polarlicht".into(), by_sun: false, day_start: "07:00".into(), night_start: "19:00".into() }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Playlist {
    pub enabled: bool,
    pub items: Vec<String>,
    /// Minutes until the next one, 0: at every start
    pub interval: i64,
    pub shuffle: bool,
    pub per_monitor: bool,
    pub position: i64,
}
impl Default for Playlist {
    fn default() -> Self {
        Self { enabled: false, items: Vec::new(), interval: 30, shuffle: false, per_monitor: false, position: 0 }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Wallpaper of all monitors without one of their own, None: off
    pub default_wallpaper: Option<String>,
    /// Name of the monitor (`\\.\DISPLAY1`) and its wallpaper, empty: off
    pub monitor_wallpapers: BTreeMap<String, String>,
    pub paused: bool,
    pub pause_on_fullscreen: bool,
    pub pause_when_covered: bool,
    pub pause_on_battery: bool,
    pub language: String,
    pub theme: String,
    pub check_updates: bool,
    pub skipped_version: Option<String>,
    pub performance: String,
    pub playlist: Playlist,
    pub hotkeys_enabled: bool,
    pub hotkeys: BTreeMap<String, String>,
    pub lock_screen_auto: bool,
    /// Colours of all wallpapers: empty, `accent`, a name like `amber` or `#rrggbb`
    pub color_theme: String,
    pub pet: String,
    /// One picture across all monitors
    pub span: bool,
    /// Empty: the current one, `random`, or an id
    pub saver_wallpaper: String,
    /// Wallpapers in the user's folder may use the internet
    pub user_network: bool,
    pub day_night: DayNight,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub embed_mode: EmbedMode,
    /// Changed properties of each wallpaper
    pub values: BTreeMap<String, Values>,
    /// Entries of other versions, kept as they are
    #[serde(flatten)]
    pub others: Values,
}

pub const HOTKEYS: [(&str, &str); 6] = [("next", "Ctrl+Alt+Right"), ("prev", "Ctrl+Alt+Left"), ("pause", "Ctrl+Alt+P"), ("gallery", "Ctrl+Alt+G"), ("lockscreen", ""), ("pomodoro", "Ctrl+Alt+T")];

pub fn default_hotkeys() -> BTreeMap<String, String> {
    HOTKEYS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_wallpaper: Some("builtin/kirschbluete".into()),
            monitor_wallpapers: BTreeMap::new(),
            paused: false,
            pause_on_fullscreen: true,
            pause_when_covered: true,
            pause_on_battery: true,
            language: "auto".into(),
            theme: "system".into(),
            check_updates: true,
            skipped_version: None,
            performance: "ausgewogen".into(),
            playlist: Playlist::default(),
            hotkeys_enabled: true,
            hotkeys: default_hotkeys(),
            lock_screen_auto: false,
            color_theme: String::new(),
            pet: String::new(),
            span: false,
            saver_wallpaper: String::new(),
            user_network: false,
            day_night: DayNight::default(),
            location_lat: None,
            location_lon: None,
            embed_mode: EmbedMode::Auto,
            values: BTreeMap::new(),
            others: Values::new(),
        }
    }
}

static DATA: OnceLock<PathBuf> = OnceLock::new();
static OWN: OnceLock<PathBuf> = OnceLock::new();

/// `--data <folder>`: keeps everything in that folder. For a second copy next to an installed one.
pub fn set_data_dir(p: PathBuf) {
    _ = OWN.set(p.clone());
    _ = DATA.set(p);
}
pub fn data_dir() -> &'static PathBuf {
    DATA.get_or_init(|| super::win::folder(&FOLDERID_RoamingAppData).join("AsciiLive"))
}
pub fn own_data_dir() -> bool {
    OWN.get().is_some()
}
/// Folder that holds the `wallpapers` and `community` of the user
pub fn documents() -> PathBuf {
    OWN.get().cloned().unwrap_or_else(|| super::win::folder(&FOLDERID_Documents).join("AsciiLive"))
}

impl Settings {
    /// The settings and whether there were any
    pub fn load() -> (Settings, bool) {
        match std::fs::read_to_string(data_dir().join("settings.json")) {
            Ok(t) => match Self::parse(&t) {
                Ok(s) => (s, true),
                Err(e) => {
                    super::log(&format!("settings.json: {e}"));
                    // Never overwrite something that could still be repaired by hand
                    _ = std::fs::copy(data_dir().join("settings.json"), data_dir().join("settings.broken.json"));
                    (Settings::default(), true)
                }
            },
            Err(_) => (Settings::default(), false),
        }
    }

    fn parse(t: &str) -> Result<Settings, serde_json::Error> {
        let mut s: Settings = serde_json::from_str(t.trim_start_matches('\u{feff}'))?;
        // The .NET version also writes this one, but it follows from `performance`
        s.others.remove("fpsMax");
        // Name of version 1.0
        if let Some(Value::String(old)) = s.others.remove("currentWallpaper") {
            s.default_wallpaper = Some(old);
        }
        for (k, v) in HOTKEYS {
            s.hotkeys.entry(k.into()).or_insert(v.into());
        }
        Ok(s)
    }

    pub fn save(&self) {
        let dir = data_dir();
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(dir)?;
            let tmp = dir.join("settings.json.tmp");
            std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
            std::fs::rename(tmp, dir.join("settings.json"))
        };
        if let Err(e) = write() {
            super::log(&format!("settings.json: {e}"));
        }
    }

    pub fn fps(&self) -> u32 {
        match self.performance.as_str() {
            "sparsam" => 15,
            "fluessig" => 30,
            "maximal" => 60,
            _ => 24,
        }
    }
    pub fn wallpaper_for(&self, monitor: &str) -> Option<&str> {
        match self.monitor_wallpapers.get(monitor) {
            Some(id) => Some(id.as_str()).filter(|i| !i.is_empty()),
            None => self.default_wallpaper.as_deref(),
        }
    }
    pub fn values(&self, id: &str) -> Values {
        self.values.get(id).cloned().unwrap_or_default()
    }
    /// `52.5,13.4`
    pub fn location(&self) -> Option<String> {
        Some(format!("{:.1},{:.1}", self.location_lat?, self.location_lon?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file_of_the_other_version() {
        let s = Settings::parse(r##"{"defaultWallpaper":"builtin/matrix","monitorWallpapers":{"\\\\.\\DISPLAY2":""},"performance":"maximal","hotkeys":{"next":"Ctrl+Alt+N"},
            "embedMode":"RaisedLayered","dayNight":{"enabled":true,"bySun":true},"values":{"builtin/matrix":{"speed":2}},"newerEntry":[1],"locationLat":52.52,"locationLon":13.4}"##).unwrap();
        assert_eq!(s.wallpaper_for("\\\\.\\DISPLAY1"), Some("builtin/matrix"));
        assert_eq!(s.wallpaper_for("\\\\.\\DISPLAY2"), None);
        assert_eq!((s.fps(), s.embed_mode, s.day_night.by_sun), (60, EmbedMode::RaisedLayered, true));
        assert_eq!((s.hotkeys["next"].as_str(), s.hotkeys["pause"].as_str()), ("Ctrl+Alt+N", "Ctrl+Alt+P"));
        assert_eq!(s.location().as_deref(), Some("52.5,13.4"));
        let t = serde_json::to_value(&s).unwrap();
        assert_eq!((&t["newerEntry"][0], &t["values"]["builtin/matrix"]["speed"]), (&Value::from(1), &Value::from(2)));
        assert_eq!(t["pauseWhenCovered"], Value::from(true));
    }

    #[test]
    fn old_name_of_the_wallpaper() {
        assert_eq!(Settings::parse(r#"{"currentWallpaper":"user/x"}"#).unwrap().default_wallpaper.as_deref(), Some("user/x"));
    }
}
