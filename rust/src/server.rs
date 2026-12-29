//! Serves wallpapers that do not belong to AsciiLive to the gallery, where they run in a browser. It is code of other people, so
//! every answer has a Content-Security-Policy: only the own folder and the engine can be reached, not the internet.

use crate::library::escape;
use std::path::{Component, Path, PathBuf};

/// The player asks for the rest of a video by itself.
const MAX_RANGE: u64 = 4 << 20;

pub struct Answer {
    pub status: i32,
    pub reason: &'static str,
    pub headers: String,
    /// File, first byte, number of bytes
    pub body: Option<(PathBuf, u64, u64)>,
}
impl Answer {
    fn empty(status: i32, reason: &'static str, headers: String) -> Answer {
        Answer { status, reason, headers, body: None }
    }
}

pub struct Site<'a> {
    pub host: &'a str,
    /// Folder with the wallpapers
    pub root: &'a Path,
    /// Folder that contains `_shared`, always the one of the program
    pub shared: &'a Path,
    pub network: bool,
    /// Another host for large videos from the same folder
    pub media: Option<&'a str>,
}

pub fn serve(url: &str, range: Option<&str>, s: &Site) -> Answer {
    let missing = || Answer::empty(404, "Not Found", String::new());
    let path = url.strip_prefix("https://").and_then(|u| u.split_once('/')).map_or("", |u| u.1);
    let Some(path) = unescape(path.split(['?', '#']).next().unwrap_or("")) else { return missing() };
    let path = path.replace('\\', "/");
    let name = path.split('/').next().unwrap_or("");
    let own = Path::new(&path);
    if name.is_empty() || path.contains(['\0', ':']) || path.ends_with('/') || !own.components().all(|c| matches!(c, Component::Normal(_))) || own.components().count() < 2 {
        return missing();
    }
    let file = (if name == "_shared" { s.shared } else { s.root }).join(own);
    let Some(size) = file.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()) else { return missing() };
    let headers = format!(
        "Content-Type: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-DNS-Prefetch-Control: off\r\nAccept-Ranges: bytes\r\nContent-Security-Policy: {}",
        mime(&file),
        policy(name, s)
    );
    match range.and_then(|r| parse_range(r.trim(), size)) {
        Some((from, to)) if from > to => Answer::empty(416, "Range Not Satisfiable", format!("Content-Range: bytes */{size}")),
        Some((from, to)) => {
            let to = to.min(from + MAX_RANGE - 1);
            let n = to - from + 1;
            Answer { status: 206, reason: "Partial Content", headers: format!("{headers}\r\nContent-Range: bytes {from}-{to}/{size}\r\nContent-Length: {n}"), body: Some((file, from, n)) }
        }
        None => Answer { status: 200, reason: "OK", headers: format!("{headers}\r\nContent-Length: {size}"), body: Some((file, 0, size)) },
    }
}

/// `bytes=0-99`, `bytes=100-` and `bytes=-500` for the last 500
fn parse_range(r: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = r.strip_prefix("bytes=")?.split_once('-')?;
    let n = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u64>().unwrap_or(u64::MAX / 2));
    let last = size.checked_sub(1);
    match (a, b) {
        ("", "") => None,
        ("", b) => Some((size.saturating_sub(n(b)?), last.unwrap_or(0))),
        (a, "") => Some((n(a)?, last.unwrap_or(0))),
        (a, b) => Some((n(a)?, n(b)?.min(last.unwrap_or(0)))),
    }
}

fn policy(name: &str, s: &Site) -> String {
    let folder = format!("/{}/", escape(name));
    let own = format!("https://{0}{folder} https://{0}/_shared/", s.host);
    let (net, socket) = if s.network { (" https:", " wss:") } else { ("", "") };
    let media = s.media.map(|m| format!(" https://{m}{folder}")).unwrap_or_default();
    format!(
        "default-src {own} blob: data:{net}; script-src {own} blob: 'unsafe-inline' 'unsafe-eval'{net}; style-src {own} 'unsafe-inline'{net}; \
         media-src {own}{media} blob: data:{net}; connect-src {own}{media} blob: data:{net}{socket}; worker-src {own} blob:; \
         frame-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'; sandbox allow-scripts allow-same-origin"
    )
}

pub fn unescape(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn mime(p: &Path) -> &'static str {
    match p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "txt" | "md" | "csv" | "glsl" | "vert" | "frag" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_the_folder() {
        let all = Path::new(env!("CARGO_MANIFEST_DIR")).join("../wallpapers");
        let s = Site { host: "user.asciilive.example", root: &all, shared: &all, network: false, media: None };
        let get = |p: &str| serve(&format!("https://user.asciilive.example/{p}"), None, &s);
        let ok = get("matrix/main.js?x=1");
        assert_eq!(ok.status, 200);
        assert!(ok.headers.contains("text/javascript") && ok.headers.contains("connect-src https://user.asciilive.example/matrix/ https://user.asciilive.example/_shared/ blob: data:;"), "{}", ok.headers);
        assert_eq!(get("_shared/ascii.js").status, 200);
        for bad in ["", "matrix", "matrix/", "matrix/../../LICENSE", "matrix/%2e%2e/%2e%2e/LICENSE", "../LICENSE", "matrix/..%5c..%5cLICENSE", "c:/windows/win.ini", "matrix/%00", "//x/y"] {
            assert_eq!(get(bad).status, 404, "{bad}");
        }
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=900-", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=-500", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=0-5000", 1000), Some((0, 999)));
        assert_eq!(parse_range("bytes=-", 1000), None);
        assert_eq!(parse_range("x", 1000), None);
        assert!(parse_range("bytes=2000-", 1000).is_some_and(|(a, b)| a > b));
    }
}
