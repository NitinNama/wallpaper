//! One wallpaper: its scripts, the stand-in for the browser around them, and the way its pictures take.
//!
//! Everything here belongs to one thread. Two wallpapers on two monitors run on two threads and share nothing.

use crate::grid::{self, Sink};
use crate::js::{self, Engine, Root, Val};
use crate::{canvas, cells, image, net, patches, rewrite, video, webgl};
use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};

const SHIM: &str = include_str!("../js/shim.js");
const GL_CONSTANTS: &str = include_str!("../js/gl_constants.json");

#[derive(Clone)]
pub struct Options {
    /// Folder of the wallpaper with its index.html
    pub dir: PathBuf,
    /// Folder of the shared scripts
    pub shared: PathBuf,
    /// Address the page believes to have, with its settings: `https://builtin.asciilive.example/matrix/index.html?p=…`
    pub url: String,
    pub lang: String,
    pub w: i32,
    pub h: i32,
    pub dpr: f64,
    /// Where a page may keep its few settings (high scores), None: nowhere
    pub storage: Option<PathBuf>,
    pub out: Out,
    /// Time stands still and is moved by `advance` (tests)
    pub simulated: bool,
    /// Never use the engine with a JIT compiler
    pub interpreter: bool,
    pub network: Network,
    /// Script that runs before the page (tests)
    pub before: String,
}

/// Addresses a page may load
#[derive(Clone, Copy, PartialEq)]
pub enum Network {
    None,
    /// The weather service and the website of AsciiLive, the same as in the browser version
    Weather,
    /// Everything with https
    All,
}

/// Where finished pictures go.
#[derive(Clone, Copy, PartialEq)]
pub enum Out {
    Window(HWND),
    /// Kept in memory, see `picture`
    Memory,
}

#[derive(Default)]
struct Mail {
    answers: Vec<(f64, u32, Vec<u8>)>,
}

/// Lets other threads wake the page.
struct Shared {
    mail: Mutex<Mail>,
    event: HANDLE,
}
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Drop for Shared {
    fn drop(&mut self) {
        unsafe { _ = CloseHandle(self.event) };
    }
}

struct State {
    o: Options,
    f: [Root; 7],
    shared: Arc<Shared>,
    started: Instant,
    clock: f64,
    fails: u32,
    go: Option<String>,
    painted: bool,
    picture: Vec<u32>,
    posts: Vec<String>,
}
/// Functions the shim returns, in the order of `State::f`
const FUNCTIONS: [&str; 7] = ["pump", "answered", "loaded", "message", "post", "resize", "pause"];

thread_local! {
    /// Milliseconds spent on drawing the grid, for measuring
    pub static DRAWING: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with_borrow_mut(|s| s.as_mut().map(f))
}

/// Starts a page. On failure the reason is returned and nothing keeps running.
pub fn open(o: Options) -> Result<(), String> {
    let want = if o.interpreter { Engine::Quick } else { Engine::Chakra };
    match start(o.clone(), want) {
        // Windows' own engine stopped learning new syntax in 2018
        Err(e) if js::engine() == Engine::Chakra && e.contains("SyntaxError") => {
            crate::log(&format!("{e} – trying the second engine"));
            close();
            start(o, Engine::Quick).inspect_err(|_| close())
        }
        r => r.inspect_err(|_| close()),
    }
}

fn start(o: Options, engine: Engine) -> Result<(), String> {
    js::open(engine);
    webgl::set_target(match o.out {
        Out::Window(h) => webgl::Target::Window(h),
        Out::Memory => webgl::Target::Hidden,
    });
    let html = std::fs::read_to_string(o.dir.join("index.html")).map_err(|e| format!("index.html: {e}"))?;
    let event = unsafe { CreateEventW(None, false, false, None) }.map_err(|e| e.to_string())?;
    let shared = Arc::new(Shared { mail: Mutex::default(), event });
    ST.set(Some(State { o: o.clone(), f: std::array::from_fn(|_| Root::new(js::undefined())), shared, started: Instant::now(), clock: 0.0, fails: 0, go: None, painted: false, picture: Vec::new(), posts: Vec::new() }));
    js::scope(|| {
        let n = js::object();
        install(n);
        for f in [canvas::install, grid::install, cells::install, webgl::install, video::install] {
            f(n);
        }
        let make = js::eval(SHIM, "shim.js")?;
        let constants = js::call(js::get(js::get(js::global(), "JSON"), "parse"), js::undefined(), &[js::string(GL_CONSTANTS)])?;
        let f = js::call(make, js::undefined(), &[n, js::number(o.w as f64), js::number(o.h as f64), js::number(o.dpr), js::string(&o.url), js::string(&o.lang), constants])?;
        with(|s| s.f = FUNCTIONS.map(|k| Root::new(js::get(f, k))));
        js::eval(&o.before, "before.js")?;
        for s in scripts(&html) {
            match s {
                Script::File(src) => {
                    let url = resolve(&src);
                    let src = url.as_deref().and_then(read_script).ok_or(format!("{src} is missing"))?;
                    js::scope(|| invoke(2, &[js::string(&format!("https://asciilive.example{}", url.as_deref().unwrap_or("")))]));
                    js::eval(&src, url.as_deref().unwrap_or(""))?;
                }
                Script::Inline(src) => drop(js::eval(&src, "index.html")?),
            }
            js::run_jobs();
        }
        js::call(js::get(f, "ready"), js::undefined(), &[])?;
        js::run_jobs();
        Ok(())
    })
}

pub fn close() {
    // The functions of the page go first, they belong to the engine
    ST.with_borrow_mut(|s| {
        if let Some(s) = s {
            s.f = std::array::from_fn(|_| Root::new(js::undefined()));
        }
    });
    video::reset();
    canvas::reset();
    cells::reset();
    grid::reset();
    webgl::close();
    js::close();
    ST.take();
}

enum Script {
    File(String),
    Inline(String),
}

/// Scripts of a page in their order.
fn scripts(html: &str) -> Vec<Script> {
    let low = html.to_ascii_lowercase();
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(i) = low[at..].find("<script").map(|i| i + at) {
        let Some(end) = low[i..].find('>').map(|e| e + i) else { break };
        let close = low[end..].find("</script").map_or(low.len(), |c| c + end);
        let tag = &html[i..end];
        // A comment before the tag switches it off
        let hidden = low[..i].rfind("<!--").is_some_and(|c| !low[c..i].contains("-->"));
        let src = low[i..end].find("src").and_then(|s| {
            let v = tag[s + 3..].trim_start().strip_prefix('=')?.trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' { v[1..].split(q).next() } else { v.split_whitespace().next() }.map(str::to_string)
        });
        match src {
            _ if hidden => {}
            Some(s) => out.push(Script::File(s)),
            None if !html[end + 1..close].trim().is_empty() => out.push(Script::Inline(html[end + 1..close].to_string())),
            None => {}
        }
        at = close;
    }
    out
}

/// `../_shared/ascii.js` as seen from the page becomes `/_shared/ascii.js`
fn resolve(src: &str) -> Option<String> {
    if src.contains("://") || src.starts_with("//") {
        return None;
    }
    let src = src.split(['?', '#']).next()?;
    let mut path: Vec<&str> = if src.starts_with('/') { Vec::new() } else { vec!["page"] };
    for p in src.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(path.pop()),
            p => path.push(p),
        }
    }
    Some(format!("/{}", path.join("/")))
}

/// File behind a path of the page. Nothing outside of its own folder and the shared scripts can be reached.
fn file(path: &str) -> Option<PathBuf> {
    let p = Path::new(path.trim_start_matches('/'));
    if !p.components().all(|c| matches!(c, Component::Normal(_))) || path.contains([':', '\\']) {
        return None;
    }
    let mut c = p.components();
    let first = c.next()?.as_os_str().to_owned();
    with(|s| if first == "_shared" { s.o.shared.join(c.as_path()) } else { s.o.dir.join(c.as_path()) }).filter(|p| p.is_file())
}

fn read_script(path: &str) -> Option<String> {
    let text = std::fs::read_to_string(file(path)?).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    Some(match path.strip_prefix("/_shared/") {
        Some(name) => rewrite::rewrite(&patches::apply(name, text)),
        None => rewrite::rewrite(text),
    })
}

fn invoke(f: usize, args: &[Val]) -> Val {
    let Some(f) = with(|s| s.f[f].val()) else { return js::undefined() };
    match js::call(f, js::undefined(), args) {
        Ok(v) => v,
        Err(e) => {
            failed(&e);
            js::undefined()
        }
    }
}
fn failed(e: &str) {
    let n = with(|s| {
        s.fails += 1;
        s.fails
    });
    if n.is_some_and(|n| n <= 20) {
        crate::log(e);
    }
}

pub fn now() -> f64 {
    with(|s| if s.o.simulated { s.clock } else { s.started.elapsed().as_secs_f64() * 1000.0 }).unwrap_or(0.0)
}
/// Moves the clock of a simulated page.
pub fn advance(ms: f64) {
    with(|s| s.clock += ms);
}

/// Does everything that is due. Returns the milliseconds until something is due again, infinity while the page rests.
pub fn pump() -> f64 {
    if let Some(sh) = with(|s| s.shared.clone()) {
        let answers = std::mem::take(&mut sh.mail.lock().unwrap().answers);
        for (id, status, body) in answers {
            js::scope(|| invoke(1, &[js::number(id), js::number(status as f64), js::string(&String::from_utf8_lossy(&body))]));
            js::run_jobs();
        }
    }
    let next = js::scope(|| js::to_f64(invoke(0, &[])));
    js::run_jobs();
    if webgl::present() {
        with(|s| s.painted = true);
    }
    (next - now()).max(0.0)
}

/// Event that is set when `pump` should run before its time.
pub fn event() -> Option<HANDLE> {
    with(|s| s.shared.event)
}

/// Message of the app, as `chrome.webview` delivers it.
pub fn message(json: &str) {
    js::scope(|| invoke(3, &[js::string(json)]));
    js::run_jobs();
}
/// Message of the window (`postMessage`), e.g. a new colour theme.
pub fn post(json: &str) {
    js::scope(|| invoke(4, &[js::string(json)]));
    js::run_jobs();
}
pub fn resize(w: i32, h: i32, dpr: f64) {
    with(|s| (s.o.w, s.o.h, s.o.dpr) = (w, h, dpr));
    js::scope(|| invoke(5, &[js::number(w as f64), js::number(h as f64), js::number(dpr)]));
    js::run_jobs();
}
pub fn pause(p: bool) {
    js::scope(|| invoke(6, &[js::boolean(p)]));
    js::run_jobs();
}

/// Address the page wants to go to (also: itself again).
pub fn wants_to_go() -> Option<String> {
    with(|s| s.go.take()).flatten()
}
pub fn posts() -> Vec<String> {
    with(|s| std::mem::take(&mut s.posts)).unwrap_or_default()
}
/// True as soon as a first picture was shown.
pub fn painted() -> bool {
    with(|s| s.painted).unwrap_or(false)
}
pub fn fails() -> u32 {
    with(|s| s.fails).unwrap_or(0)
}

/// True once after the graphics driver was reset: everything of the page has to be made again.
pub fn lost() -> bool {
    webgl::lost()
}

/// The picture that is on the screen right now
pub fn capture() -> Option<(u32, u32, Vec<u8>)> {
    if webgl::shown().is_some() {
        // The picture of a window is gone after it was shown, so it is copied while the next one is on its way
        webgl::capture_next();
        for _ in 0..200 {
            let wait = pump();
            if let Some(p) = webgl::captured() {
                return Some(p);
            }
            if !wait.is_finite() {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_secs_f64(wait.min(100.0) / 1000.0));
        }
        return None;
    }
    let (w, h) = with(|s| (s.o.w as usize, s.o.h as usize))?;
    let mut px = vec![0u32; w * h];
    grid::invalidate();
    grid::with(|g| g.draw(&mut Memory { w, px: &mut px }));
    Some((w as u32, h as u32, rgba(&px)))
}
fn rgba(px: &[u32]) -> Vec<u8> {
    px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect()
}

fn allowed(url: &str, n: Network) -> bool {
    let host = url.strip_prefix("https://").and_then(|u| u.split(['/', '?', '#']).next()).unwrap_or("");
    match n {
        Network::None => false,
        Network::Weather => host == "samet04.github.io" || host.ends_with(".open-meteo.com"),
        Network::All => !host.is_empty(),
    }
}

/// Copies strips to a window. There is no buffer in between: the desktop compositor keeps the picture.
struct Window {
    dc: HDC,
}
impl Sink for Window {
    fn strip(&mut self, x: i32, y: i32, w: i32, h: i32, stride: i32, px: &[u32]) {
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: stride, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        unsafe { SetDIBitsToDevice(self.dc, x, y, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as _, &info, DIB_RGB_COLORS) };
    }
}
struct Memory<'a> {
    w: usize,
    px: &'a mut [u32],
}
impl Sink for Memory<'_> {
    fn strip(&mut self, x: i32, y: i32, w: i32, h: i32, stride: i32, px: &[u32]) {
        for j in 0..h as usize {
            let to = (y as usize + j) * self.w + x as usize;
            self.px[to..to + w as usize].copy_from_slice(&px[j * stride as usize..][..w as usize]);
        }
    }
}

/// Shows the character grid. Called by the grid after every frame and by the window after it was uncovered.
pub fn paint() {
    let t = Instant::now();
    show_grid();
    DRAWING.set(DRAWING.get() + t.elapsed().as_secs_f64() * 1000.0);
}
fn show_grid() {
    let Some((out, w, h)) = with(|s| (s.o.out, s.o.w as usize, s.o.h as usize)) else { return };
    grid::with(|g| {
        // A pet walks in front of a WebGL picture
        if webgl::shown().is_some() {
            return webgl::overlay(g.w as i32, g.h as i32, |sink| g.draw(sink));
        }
        match out {
            Out::Window(hwnd) => unsafe {
                let dc = GetDC(Some(hwnd));
                g.draw(&mut Window { dc });
                ReleaseDC(Some(hwnd), dc);
            },
            Out::Memory => drop(with(|s| {
                s.picture.resize(w * h, 0);
                g.draw(&mut Memory { w, px: &mut s.picture });
            })),
        }
    });
    with(|s| s.painted = true);
}

/// Everything has to appear again, e.g. after another window destroyed it.
pub fn repaint() {
    grid::invalidate();
    if webgl::shown().is_none() {
        paint();
    }
}

/// The current picture as RGBA (only with `Out::Memory`).
pub fn picture() -> Option<(u32, u32, Vec<u8>)> {
    if let Some(p) = webgl::read_back() {
        return Some(p);
    }
    with(|s| (s.o.w as u32, s.o.h as u32, rgba(&s.picture)))
}

/// A page without the engine drew on its own canvas: stretch it over the window.
fn blit(id: usize) {
    let Some((out, w, h)) = with(|s| (s.o.out, s.o.w, s.o.h)) else { return };
    canvas::with_pixels(id, |cw, ch, p| {
        let bgr: Vec<u32> = p.chunks_exact(4).map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]])).collect();
        match out {
            Out::Window(hwnd) => unsafe {
                let dc = GetDC(Some(hwnd));
                let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: cw as i32, biHeight: -(ch as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
                SetStretchBltMode(dc, HALFTONE);
                StretchDIBits(dc, 0, 0, w, h, 0, 0, cw as i32, ch as i32, Some(bgr.as_ptr() as _), &info, DIB_RGB_COLORS, SRCCOPY);
                ReleaseDC(Some(hwnd), dc);
            },
            Out::Memory => drop(with(|s| {
                s.picture = (0..h as usize * w as usize).map(|i| bgr[(i / w as usize * ch as usize / h as usize) * cw as usize + i % w as usize * cw as usize / w as usize]).collect();
            })),
        }
    });
    with(|s| s.painted = true);
}

fn install(n: Val) {
    let list: [(&str, js::Native); 14] = [
        ("now", |_| Ok(js::number(now()))),
        ("log", |a| {
            crate::log(&a.s(0));
            Ok(js::undefined())
        }),
        ("fail", |a| {
            failed(&a.s(0));
            Ok(js::undefined())
        }),
        ("go", |a| {
            let u = a.s(0);
            with(|s| s.go = Some(u));
            Ok(js::undefined())
        }),
        ("post", |a| {
            let m = a.s(0);
            with(|s| s.posts.push(m));
            Ok(js::undefined())
        }),
        // read(path): text of a file next to the page or null
        ("read", |a| Ok(file(&page_path(&a.s(0))).and_then(|p| std::fs::read(p).ok()).map_or_else(js::null, |b| js::string(&String::from_utf8_lossy(&b))))),
        // size(path): bytes of a file next to the page or -1
        ("size", |a| Ok(js::number(own_file(&a.s(0)).and_then(|p| p.metadata().ok()).filter(|m| m.is_file()).map_or(-1.0, |m| m.len() as f64)))),
        // script(path): loads and runs a script, returns whether it was found
        ("script", |a| {
            let path = page_path(&a.s(0));
            let Some(src) = read_script(&path) else { return Ok(js::boolean(false)) };
            if let Err(e) = js::eval(&src, &path) {
                failed(&e);
            }
            Ok(js::boolean(true))
        }),
        ("http", |a| {
            let (id, url) = (a.f(0), a.s(1));
            if let Some((sh, network)) = with(|s| (s.shared.clone(), s.o.network)) {
                std::thread::spawn(move || {
                    let answer = if allowed(&url, network) { net::get(&url, 8 << 20) } else { Err("this address is not allowed".into()) };
                    let (status, body) = answer.unwrap_or_else(|e| {
                        crate::log(&format!("{}: {e}", url.split('?').next().unwrap_or("")));
                        (0, Vec::new())
                    });
                    sh.mail.lock().unwrap().answers.push((id, status, body));
                    unsafe { _ = SetEvent(sh.event) };
                });
            }
            Ok(js::undefined())
        }),
        // image(path or data address): [number, width, height] or null
        ("image", |a| {
            let src = a.s(0);
            let p = match src.strip_prefix("data:") {
                Some(d) => image::decode(&image::base64(d.split_once(',').map_or("", |d| d.1))).ok(),
                None => file(&page_path(&src)).and_then(|p| image::load(&p).ok()),
            };
            let Some(p) = p else { return Ok(js::null()) };
            let (w, h) = (p.w, p.h);
            let Some(id) = canvas::add_picture(w, h, p.rgba) else { return Ok(js::null()) };
            js::eval(&format!("[{id},{w},{h}]"), "image")
        }),
        ("blit", |a| {
            blit(a.u(0) as usize);
            Ok(js::undefined())
        }),
        ("loadStorage", |_| {
            let p = with(|s| s.o.storage.clone()).flatten();
            Ok(js::string(&p.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default()))
        }),
        ("saveStorage", |a| {
            if let Some(p) = with(|s| s.o.storage.clone()).flatten().filter(|_| a.s(0).len() < 1 << 20) {
                _ = std::fs::write(p, a.s(0));
            }
            Ok(js::undefined())
        }),
        ("engine", |_| Ok(js::string(if js::engine() == Engine::Chakra { "chakra" } else { "quickjs" }))),
    ];
    for (name, f) in list {
        js::set(n, name, js::function(name, f, 0));
    }
}

/// A file next to the page, for an address that a script gave
pub fn own_file(address: &str) -> Option<PathBuf> {
    file(&page_path(address))
}

/// Paths come from the address of the page (`/matrix/wallpaper.json`); only the part behind its folder counts.
fn page_path(p: &str) -> String {
    match p.trim_start_matches('/').split_once('/') {
        Some(("_shared", rest)) => format!("/_shared/{rest}"),
        Some((_, rest)) => format!("/page/{rest}"),
        None => format!("/page/{p}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_scripts() {
        let html = "<html><script src=\"../_shared/ascii.js\"></script><!-- <script src='off.js'></script> --><SCRIPT SRC='main.js' defer></SCRIPT><script>let a = 1;</script></html>";
        let s: Vec<String> = scripts(html).into_iter().map(|s| match s { Script::File(f) => format!("F{f}"), Script::Inline(i) => format!("I{i}") }).collect();
        assert_eq!(s, ["F../_shared/ascii.js", "Fmain.js", "Ilet a = 1;"]);
    }

    #[test]
    fn paths_stay_inside() {
        assert_eq!(resolve("../_shared/ascii.js").as_deref(), Some("/_shared/ascii.js"));
        assert_eq!(resolve("main.js?v=2").as_deref(), Some("/page/main.js"));
        assert_eq!(resolve("../../../../secret").as_deref(), Some("/secret"));
        assert_eq!(resolve("https://evil.example/x.js"), None);
        let ok = |u: &str| allowed(u, Network::Weather);
        assert!(ok("https://api.open-meteo.com/v1/forecast?x=1"));
        assert!(!ok("https://example.com/.open-meteo.com") && !ok("https://open-meteo.com.example/") && !ok("http://api.open-meteo.com/"));
        assert_eq!(page_path("/matrix/data/a.json"), "/page/data/a.json");
        assert!(file("/page/../../x").is_none());
        assert!(file("/page/c:/windows/win.ini").is_none());
    }
}
