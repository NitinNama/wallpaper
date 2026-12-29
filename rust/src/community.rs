//! Loads wallpapers from the community gallery of the website. Its index gives the size and the checksum of each file: only files
//! from there, only known types, and only what fits exactly. It still is code of other people, so the gallery warns before, and
//! these wallpapers run without network and without a compiler.

use crate::library;
use crate::net;
use serde_json::Value;
use std::path::Path;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

const BASE: &str = "https://samet04.github.io/AsciiLive/community/";
const MAX_FILES: usize = 60;
const MAX_BYTES: u64 = 30 << 20;
const TYPES: [&str; 15] = ["html", "js", "json", "css", "png", "jpg", "jpeg", "webp", "gif", "svg", "txt", "md", "woff2", "mp4", "webm"];

/// Lower case letters, digits and hyphens
fn is_slug(s: &str) -> bool {
    (1..=51).contains(&s.len()) && !s.starts_with('-') && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
/// At most five simple names, none of them hidden or a way out of the folder
fn is_path(s: &str) -> bool {
    let name = |p: &str| p.bytes().enumerate().all(|(i, b)| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || (b == b'.' && i > 0)) && !p.is_empty();
    s.split('/').count() <= 5 && s.split('/').all(name)
}
fn known_type(s: &str) -> bool {
    s.rsplit_once('.').is_some_and(|(_, e)| TYPES.contains(&e.to_lowercase().as_str()))
}

pub fn sha256(data: &[u8]) -> String {
    let mut h = [0u8; 32];
    unsafe { _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut h) };
    h.iter().map(|b| format!("{b:02x}")).collect()
}

struct File {
    path: String,
    size: u64,
    hash: String,
}
/// Files of a wallpaper according to the index
fn files(index: &Value, slug: &str) -> Result<Vec<File>, String> {
    let item = index["wallpapers"].as_array().and_then(|l| l.iter().find(|w| w["id"] == slug)).ok_or("not in the index")?;
    let list: Option<Vec<File>> = item["files"].as_array().ok_or("no files")?.iter().map(|f| Some(File { path: f["path"].as_str()?.into(), size: f["size"].as_u64()?, hash: f["sha256"].as_str()?.to_lowercase() })).collect();
    let list = list.ok_or("bad index")?;
    let sum = list.iter().fold(0u64, |s, f| s.saturating_add(f.size));
    if list.is_empty() || list.len() > MAX_FILES || sum > MAX_BYTES {
        return Err("too large".into());
    }
    if list.iter().any(|f| !is_path(&f.path) || !known_type(&f.path)) || !list.iter().any(|f| f.path == "wallpaper.json") {
        return Err("files that are not allowed".into());
    }
    Ok(list)
}

/// Returns the id of the wallpaper.
pub fn install(slug: &str, tell: impl Fn(i32)) -> Result<String, String> {
    if !is_slug(slug) {
        return Err("bad name".into());
    }
    let load = |path: &str, limit: usize| match net::get(&format!("{BASE}{path}"), limit)? {
        (200, d) => Ok(d),
        (s, _) => Err(format!("{path}: status {s}")),
    };
    let index: Value = serde_json::from_slice(&load("index.json", 4 << 20)?).map_err(|e| e.to_string())?;
    let list = files(&index, slug)?;
    let dir = library::community_dir();
    // Names with _ are not shown
    let tmp = dir.join(format!("_{slug}-{:08x}", crate::app::random(u32::MAX)));
    let run = || -> Result<(), String> {
        let (sum, mut done) = (list.iter().map(|f| f.size).sum::<u64>().max(1), 0);
        for f in &list {
            let d = load(&format!("wallpapers/{slug}/{}", f.path), f.size as usize)?;
            if d.len() as u64 != f.size || sha256(&d) != f.hash {
                return Err(format!("{} is damaged", f.path));
            }
            let to = tmp.join(&f.path);
            std::fs::create_dir_all(to.parent().unwrap_or(&tmp)).and_then(|_| std::fs::write(&to, d)).map_err(|e| e.to_string())?;
            done += f.size;
            tell((done * 100 / sum) as i32);
        }
        check(&tmp)?;
        let to = dir.join(slug);
        if to.exists() {
            std::fs::remove_dir_all(&to).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, to).map_err(|e| e.to_string())
    };
    let r = run();
    _ = std::fs::remove_dir_all(&tmp);
    r.map(|_| format!("community/{slug}"))
}

/// The start page has to be in the folder. Community wallpapers get no sound, no place and no data of the system.
fn check(dir: &Path) -> Result<(), String> {
    let file = dir.join("wallpaper.json");
    let mut m = library::read_json(&file).filter(Value::is_object).ok_or("bad wallpaper.json")?;
    let entry = m["entry"].as_str().unwrap_or("index.html");
    if !is_path(entry) || !dir.join(entry).is_file() {
        return Err("no start page".into());
    }
    let o = m.as_object_mut().unwrap();
    for k in ["systemTile", "mediaTile", "pomodoroTile", "audioTile", "editor", "editorType", "hidden"] {
        o.shift_remove(k);
    }
    if let Some(p) = o.get_mut("properties").and_then(Value::as_object_mut) {
        p.shift_remove("autoPlace");
    }
    std::fs::write(file, serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

#[cfg(test)]
#[test]
fn only_safe_files() {
    assert!(is_slug("my-rain2") && !is_slug("-x") && !is_slug("../x") && !is_slug("X") && !is_slug(""));
    assert!(is_path("img/a.b.png") && !is_path("../a.js") && !is_path("a//b.js") && !is_path(".git/x.js") && !is_path("c:/x.js") && !is_path("a\\b.js"));
    assert!(known_type("a.JS") && !known_type("a.exe") && !known_type("js"));
    assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let i = |f: Value| serde_json::json!({"wallpapers": [{"id": "x", "files": f}]});
    let one = |p: &str, n: u64| serde_json::json!({"path": p, "size": n, "sha256": "00"});
    assert!(files(&i(serde_json::json!([one("wallpaper.json", 5), one("main.js", 9)])), "x").is_ok());
    assert!(files(&i(serde_json::json!([one("wallpaper.json", 5), one("run.exe", 9)])), "x").is_err());
    assert!(files(&i(serde_json::json!([one("wallpaper.json", MAX_BYTES + 1)])), "x").is_err());
    assert!(files(&i(serde_json::json!([one("main.js", 5)])), "x").is_err());
}
