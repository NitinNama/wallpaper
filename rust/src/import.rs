//! Makes wallpapers from the user's photos, videos and GIFs. The conversion to characters happens live in the wallpaper; here only
//! a folder with a small copy is made below `Documents\AsciiLive\wallpapers`.

use crate::app::{self, App};
use crate::{image, library, loc, system};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Media::MediaProperties::*;
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::FileProperties::VideoOrientation;
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};
use windows::core::HSTRING;

const PHOTO_SIDE: u32 = 1600;
const VIDEO_LINES: u32 = 720;
/// The browser in the gallery can play these
const PLAYABLE: [&str; 6] = ["mp4", "m4v", "mov", "webm", "mkv", "ogv"];
const ANIMATED: [&str; 2] = ["gif", "webp"];
/// Windows can convert these
const OTHERS: [&str; 9] = ["avi", "wmv", "mpg", "mpeg", "m2ts", "mts", "ts", "3gp", "asf"];

static CANCEL: AtomicBool = AtomicBool::new(false);

fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
fn is_video(p: &Path) -> bool {
    let e = extension(p);
    PLAYABLE.iter().chain(&ANIMATED).chain(&OTHERS).any(|x| *x == e)
}

/// Asks for photos. Must run in a `free` task, as the next one.
pub fn pick_photos() {
    files(system::pick_files(&loc::get("pickPhotos"), &loc::get("images"), "*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.tif;*.tiff"), true);
}
pub fn pick_videos() {
    let all: Vec<String> = PLAYABLE.iter().chain(&ANIMATED).chain(&OTHERS).map(|e| format!("*.{e}")).collect();
    files(system::pick_files(&loc::get("pickVideos"), &loc::get("videos"), &all.join(";")), false);
}
pub fn cancel() {
    CANCEL.store(true, Ordering::Relaxed);
}

fn progress(name: String, percent: i32, done: bool) {
    app::later(move |a| a.post(json!({"type": "import", "name": name, "percent": percent, "done": done})));
}

/// Imports photos and videos. The first video opens in the editor. `photos`: also GIFs are taken as pictures
pub fn files(list: Vec<PathBuf>, photos: bool) {
    if list.is_empty() || app::with(|a| std::mem::replace(&mut a.importing, true)) != Some(false) {
        return;
    }
    CANCEL.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (mut first_photo, mut first_video, mut count, mut errors) = (None, None, 0, Vec::new());
        for f in &list {
            if CANCEL.load(Ordering::Relaxed) {
                break;
            }
            let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let video = !photos && is_video(f);
            let r = if video {
                progress(name.clone(), 0, false);
                import_video(f, &mut |p| progress(name.clone(), p, false))
            } else {
                import_photo(f)
            };
            match r {
                Ok(id) if video => first_video = first_video.or(Some(id)),
                Ok(id) => {
                    count += 1;
                    first_photo = first_photo.or(Some(id));
                }
                Err(_) if CANCEL.load(Ordering::Relaxed) => {}
                Err(e) => errors.push(format!("{name}: {e}")),
            }
        }
        progress(String::new(), 100, true);
        app::later(move |a: &mut App| {
            a.importing = false;
            let first = first_video.clone().or(first_photo);
            if first.is_some() {
                a.rescan(first.as_deref());
            }
            if let Some(v) = first_video {
                a.post(json!({"type": "openEditor", "id": v}));
            } else if count > 0 {
                a.toast(&if count == 1 { loc::get("imported1") } else { loc::fill("importedN", &[&count.to_string()]) });
            }
            if !errors.is_empty() {
                let text = format!("{}\n\n{}", loc::get(if photos { "importErrors" } else { "importErrorsAny" }), errors.join("\n"));
                app::free(move || _ = crate::win::message(system::owner(), &text, MB_OK | MB_ICONWARNING));
            }
        });
    });
}

/// Makes the folder, removes it again if something goes wrong, and returns the id of the wallpaper.
fn create(kind: &str, file: &Path, fill: impl FnOnce(&Path, &str) -> Result<(), String>) -> Result<String, String> {
    let name = file.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let base = format!("{kind}-{}", simple(&name));
    let dir = (1..).map(|n| library::user_dir().join(if n == 1 { base.clone() } else { format!("{base}-{n}") })).find(|d| !d.exists()).unwrap();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    match fill(&dir, &name) {
        Ok(()) => Ok(format!("user/{}", dir.file_name().unwrap_or_default().to_string_lossy())),
        Err(e) => {
            _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

/// Name for a folder: letters, digits and single hyphens
fn simple(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(40).collect();
    if out.is_empty() { "bild".into() } else { out }
}
fn pretty(s: &str, fallback: &str) -> String {
    let s = s.replace(['_', '-'], " ").trim().to_string();
    if s.is_empty() { fallback.into() } else { s }
}

fn write_manifest(dir: &Path, template: &str, name: String) -> Result<(), String> {
    let mut m = library::read_json(&library::builtin_dir().join("_shared").join(template)).ok_or("the template is missing")?;
    let o = m.as_object_mut().ok_or("the template is broken")?;
    o.shift_remove("_info");
    o.insert("name".into(), name.into());
    o.insert("author".into(), std::env::var("USERNAME").unwrap_or_default().into());
    std::fs::write(dir.join("wallpaper.json"), serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

const PHOTO_HTML: &str = "<!doctype html>\n<html lang=\"de\">\n<head>\n  <meta charset=\"utf-8\">\n  <title>Foto</title>\n</head>\n<body>\n  <script src=\"../_shared/ascii.js\"></script>\n  <script src=\"../_shared/photo.js\"></script>\n  <script src=\"main.js\"></script>\n</body>\n</html>\n";
const PHOTO_JS: &str = "// Imported photo. The effects can be set in the gallery, or in more detail here,\n// e.g. effects: [{ type: \"water\", rect: [0, 0.7, 1, 1] }] - see _shared/photo.js.\nAsciiPhoto({ image: \"photo.jpg\", effects: [] });\n";

fn import_photo(file: &Path) -> Result<String, String> {
    create("foto", file, |dir, name| {
        let e = |e: windows::core::Error| e.message();
        let p = image::shrink(&image::load(file).map_err(e)?, PHOTO_SIDE).map_err(e)?;
        image::save(&dir.join("photo.jpg"), p.w, p.h, &p.rgba, Some(0.88)).map_err(e)?;
        write_manifest(dir, "photo-template.json", pretty(name, "Mein Foto"))?;
        std::fs::write(dir.join("index.html"), PHOTO_HTML).and_then(|_| std::fs::write(dir.join("main.js"), PHOTO_JS)).map_err(|e| e.to_string())
    })
}

fn import_video(file: &Path, tell: &mut dyn FnMut(i32)) -> Result<String, String> {
    let ext = extension(file);
    create("video", file, |dir, name| {
        let target = if ANIMATED.contains(&ext.as_str()) {
            copy(file, &dir.join(format!("video.{ext}")), tell)?;
            format!("video.{ext}")
        } else if convert(file, dir, tell).unwrap_or_else(|e| {
            crate::log(&format!("video: {}", e.message()));
            false
        }) {
            "video.mp4".into()
        } else {
            _ = std::fs::remove_file(dir.join("video.mp4"));
            if CANCEL.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            if !PLAYABLE.contains(&ext.as_str()) {
                return Err(loc::get("videoUnsupported"));
            }
            let t = if ["webm", "mkv", "ogv"].contains(&ext.as_str()) { "video.webm" } else { "video.mp4" };
            copy(file, &dir.join(t), tell)?;
            t.into()
        };
        write_manifest(dir, "video-template.json", pretty(name, "Mein Video"))?;
        let src = library::builtin_dir().join("_video");
        let js = std::fs::read_to_string(src.join("main.js")).map_err(|e| e.to_string())?;
        std::fs::copy(src.join("index.html"), dir.join("index.html")).and_then(|_| std::fs::write(dir.join("main.js"), js.replace("video.mp4", &target))).map_err(|e| e.to_string())
    })
}

/// Converts with Windows to H.264 with at most 720 lines, which is plenty for characters and saves a lot while playing.
/// `false`: the original is fine or cannot be read.
fn convert(file: &Path, dir: &Path, tell: &mut dyn FnMut(i32)) -> windows::core::Result<bool> {
    let source = StorageFile::GetFileFromPathAsync(&HSTRING::from(file.as_os_str()))?.join()?;
    let info = MediaEncodingProfile::CreateFromFileAsync(&source)?.join()?;
    let Ok(v) = info.Video() else { return Ok(false) };
    let (w, h) = (v.Width()?, v.Height()?);
    if w == 0 || h == 0 {
        return Ok(false);
    }
    let rate = v.FrameRate()?;
    let (num, den) = (rate.Numerator()?, rate.Denominator()?);
    let fps = if den > 0 { num as f64 / den as f64 } else { 0.0 };
    let ext = extension(file);
    let native = ["mp4", "m4v"].contains(&ext.as_str()) || (ext == "mov" && v.Subtype()?.to_string().eq_ignore_ascii_case("H264"));
    let small = w.min(h) <= 800 && fps <= 31.0;
    if small && (native || ext == "webm") {
        return Ok(false);
    }
    // Phones save upright videos with a rotation, which may get lost
    if native && source.Properties()?.GetVideoPropertiesAsync()?.join()?.Orientation()? != VideoOrientation::Normal {
        return Ok(false);
    }
    let k = (VIDEO_LINES as f64 / w.min(h) as f64).min(1.0);
    let even = |x: u32| ((x as f64 * k / 2.0).round() as u32 * 2).max(2);
    let p = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD720p)?;
    let out = p.Video()?;
    out.SetWidth(even(w))?;
    out.SetHeight(even(h))?;
    out.SetBitrate(6_000_000)?;
    let r = out.FrameRate()?;
    let keep = fps > 1.0 && fps <= 31.0;
    r.SetNumerator(if keep { num } else { 30 })?;
    r.SetDenominator(if keep { den } else { 1 })?;
    // Wallpapers are silent
    p.SetAudio(None)?;
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.join()?;
    let target = folder.CreateFileAsync(&HSTRING::from("video.mp4"), CreationCollisionOption::ReplaceExisting)?.join()?;
    let coder = MediaTranscoder::new()?;
    coder.SetHardwareAccelerationEnabled(true)?;
    let ready = coder.PrepareFileTranscodeAsync(&source, &target, &p)?.join()?;
    if !ready.CanTranscode()? {
        return Ok(false);
    }
    let work = ready.TranscodeAsync()?;
    let percent = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let own = percent.clone();
    work.SetProgress(&windows_future::AsyncActionProgressHandler::new(move |_, p| {
        own.store(*p as i32, Ordering::Relaxed);
        Ok(())
    }))?;
    let mut last = 0;
    while work.Status()? == windows_future::AsyncStatus::Started {
        if CANCEL.load(Ordering::Relaxed) {
            work.Cancel()?;
        }
        let now = percent.load(Ordering::Relaxed);
        if now != last {
            last = now;
            tell(now);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    work.GetResults()?;
    Ok(std::fs::metadata(dir.join("video.mp4")).is_ok_and(|m| m.len() > 1000))
}

fn copy(from: &Path, to: &Path, tell: &mut dyn FnMut(i32)) -> Result<(), String> {
    use std::io::{Read, Write};
    let run = |tell: &mut dyn FnMut(i32)| -> std::io::Result<()> {
        let (mut a, mut b) = (std::fs::File::open(from)?, std::fs::File::create(to)?);
        let (size, mut done, mut buf) = (a.metadata()?.len().max(1), 0, vec![0; 1 << 20]);
        loop {
            let n = a.read(&mut buf)?;
            if n == 0 {
                return Ok(());
            }
            if CANCEL.load(Ordering::Relaxed) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            b.write_all(&buf[..n])?;
            done += n as u64;
            tell((done * 100 / size) as i32);
        }
    };
    run(tell).map_err(|e| e.to_string())
}

#[cfg(test)]
#[test]
fn names() {
    assert_eq!(simple("Mein Urlaub (2024)_01"), "mein-urlaub-2024-01");
    assert_eq!(simple("***"), "bild");
    assert_eq!(pretty("a_b-c", "x"), "a b c");
    assert!(is_video(Path::new("x.MP4")) && !is_video(Path::new("x.jpg")));
}

/// Needs a file: `ASCIILIVE_IMPORT=<file> ASCIILIVE_TARGET=<empty folder> cargo test converts -- --ignored`
#[cfg(test)]
#[test]
#[ignore]
fn converts() {
    let var = |n: &str| std::path::PathBuf::from(std::env::var_os(n).unwrap());
    let (file, dir) = (var("ASCIILIVE_IMPORT"), var("ASCIILIVE_TARGET"));
    let mut seen = Vec::new();
    let r = convert(&file, &dir, &mut |p| seen.push(p));
    println!("{r:?} {seen:?}");
    assert!(r.unwrap());
}
