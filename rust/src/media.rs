//! The music that plays right now, for the tile "Now playing". It only reads the media controls of Windows, nothing is kept or sent.

use crate::{image, stats::round};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Media::Control::*;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

/// Side of the small album picture
const ART: usize = 24;

pub struct Media(Arc<AtomicBool>);
impl Drop for Media {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Calls `f` every second with a message for the wallpapers. The album picture is only part of the first message about a title.
pub fn start(f: impl Fn(String) + Send + 'static) -> Media {
    let stop = Arc::new(AtomicBool::new(false));
    let own = stop.clone();
    std::thread::spawn(move || {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut manager = None;
        let mut last = String::new();
        let mut tick = 0u32;
        while !own.load(Ordering::Relaxed) {
            if tick % 4 == 0 {
                let r = read(&mut manager, &mut last).unwrap_or_else(|e| {
                    // The player may just have been closed: connect again next time
                    crate::log(&format!("media: {}", e.message()));
                    manager = None;
                    serde_json::json!({"type": "media", "title": ""})
                });
                f(r.to_string());
            }
            tick += 1;
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    Media(stop)
}

type Session = GlobalSystemMediaTransportControlsSession;

fn plays(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

/// The session that really plays something, otherwise Windows may show a paused browser tab.
fn pick(m: &GlobalSystemMediaTransportControlsSessionManager) -> Option<Session> {
    let current = m.GetCurrentSession().ok();
    if current.as_ref().is_some_and(plays) {
        return current;
    }
    let all = m.GetSessions().ok()?;
    all.into_iter().find(plays).or(current)
}

fn read(manager: &mut Option<GlobalSystemMediaTransportControlsSessionManager>, last: &mut String) -> windows::core::Result<serde_json::Value> {
    let none = serde_json::json!({"type": "media", "title": ""});
    let m = match manager {
        Some(m) => m,
        None => manager.insert(GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?),
    };
    let Some(s) = pick(m) else {
        last.clear();
        return Ok(none);
    };
    let p = s.TryGetMediaPropertiesAsync()?.join()?;
    let title = p.Title()?.to_string();
    if title.trim().is_empty() {
        last.clear();
        return Ok(none);
    }
    let (artist, album) = (p.Artist()?.to_string(), p.AlbumTitle()?.to_string());
    let artist = if artist.trim().is_empty() { p.AlbumArtist()?.to_string() } else { artist };
    let playing = plays(&s);
    let (mut pos, mut dur) = (0.0, 0.0);
    if let Ok(t) = s.GetTimelineProperties() {
        let start = t.StartTime()?.Duration;
        dur = ((t.EndTime()?.Duration - start) as f64 / 1e7).max(0.0);
        pos = ((t.Position()?.Duration - start) as f64 / 1e7).max(0.0);
        // Windows only reports the position now and then: add the time since
        let now = unsafe { GetSystemTimeAsFileTime() };
        let since = (((now.dwHighDateTime as i64) << 32 | now.dwLowDateTime as i64) - t.LastUpdatedTime()?.UniversalTime) as f64 / 1e7;
        if playing && since > 0.0 && since < 36000.0 {
            pos += since;
        }
        if dur > 0.0 {
            pos = pos.min(dur);
        }
    }
    let mut out = serde_json::json!({"type": "media", "title": title, "artist": artist, "album": album, "playing": playing, "pos": round(pos, 1), "dur": round(dur, 1)});
    // The picture only comes with a new title
    let key = format!("{title}|{artist}|{album}");
    if *last != key {
        *last = key;
        out["art"] = p.Thumbnail().ok().and_then(|t| art(&t).ok()).into();
    }
    Ok(out)
}

/// The album picture, 24 x 24 RGB as base64
fn art(t: &IRandomAccessStreamReference) -> windows::core::Result<String> {
    let s = t.OpenReadAsync()?.join()?;
    let size = s.Size()?.min(16 << 20) as u32;
    let r = DataReader::CreateDataReader(&s)?;
    r.LoadAsync(size)?.join()?;
    let mut data = vec![0u8; size as usize];
    r.ReadBytes(&mut data)?;
    let p = image::decode(&data)?;
    // The square in the middle, videos have wide pictures
    let (w, h) = (p.w as usize, p.h as usize);
    let side = w.min(h);
    let (x0, y0) = ((w - side) / 2, (h - side) / 2);
    let mut rgb = Vec::with_capacity(ART * ART * 3);
    for y in 0..ART {
        for x in 0..ART {
            let range = |i: usize| i * side / ART..((i + 1) * side / ART).max(i * side / ART + 1);
            let (mut sum, mut n) = ([0u32; 3], 0);
            for py in range(y) {
                for px in range(x) {
                    let o = ((y0 + py) * w + x0 + px) * 4;
                    (0..3).for_each(|c| sum[c] += p.rgba[o + c] as u32);
                    n += 1;
                }
            }
            rgb.extend(sum.map(|s| (s / n) as u8));
        }
    }
    Ok(image::to_base64(&rgb))
}
