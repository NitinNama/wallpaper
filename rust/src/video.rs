//! Videos, animated GIF and WebP pictures for `video.js`. Windows plays the videos (Media Foundation, without the graphics chip,
//! which would need much more memory). Only the picture that is shown right now is kept.

use crate::js::{self, Args, Val};
use crate::{canvas, image, page};
use std::cell::{Cell, RefCell};
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{RECT, S_OK};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::{BSTR, Interface, Result, implement};

/// The engine insists on somebody to talk to. The page asks for the state instead.
#[implement(IMFMediaEngineNotify)]
struct Listener;
impl IMFMediaEngineNotify_Impl for Listener_Impl {
    fn EventNotify(&self, _: u32, _: usize, _: u32) -> Result<()> {
        Ok(())
    }
}

struct Video {
    engine: IMFMediaEngine,
    target: Option<(u32, u32, IWICBitmap)>,
    picture: Option<usize>,
    /// A picture that nobody has fetched yet
    news: bool,
    /// Since when the first picture after opening or jumping is missing
    waiting: Option<Instant>,
}
impl Drop for Video {
    fn drop(&mut self) {
        unsafe { _ = self.engine.Shutdown() };
    }
}

struct Animation {
    reader: Reader,
    w: u32,
    h: u32,
    /// Number of the frame in `screen`, None before the first
    at: Option<usize>,
    /// Straight RGBA
    screen: Vec<u8>,
    picture: Option<usize>,
    data: Vec<u8>,
}
enum Reader {
    Gif(Box<gif::Decoder<Cursor<Vec<u8>>>>, After),
    WebP(Box<image_webp::WebPDecoder<BufReader<Cursor<Vec<u8>>>>>),
}
/// What happens with a GIF frame before the next one is drawn
enum After {
    Keep,
    Clear([usize; 4]),
    Back(Vec<u8>),
}

thread_local! {
    static VIDEOS: RefCell<Vec<Option<Video>>> = const { RefCell::new(Vec::new()) };
    static ANIMATIONS: RefCell<Vec<Animation>> = const { RefCell::new(Vec::new()) };
    static STARTED: Cell<bool> = const { Cell::new(false) };
}

pub fn reset() {
    VIDEOS.take();
    ANIMATIONS.take();
    if STARTED.replace(false) {
        unsafe { _ = MFShutdown() };
    }
}

fn open(path: &Path) -> Result<Video> {
    unsafe {
        if !STARTED.get() {
            _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            STARTED.set(true);
        }
        let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        let mut a = None;
        MFCreateAttributes(&mut a, 2)?;
        let a = a.ok_or(windows::core::Error::empty())?;
        let listener: IMFMediaEngineNotify = Listener.into();
        a.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &listener)?;
        a.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        let engine = factory.CreateInstance(0, &a)?;
        let v = Video { engine, target: None, picture: None, news: false, waiting: Some(Instant::now()) };
        v.engine.SetMuted(true)?;
        v.engine.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)?;
        v.engine.SetSource(&BSTR::from(path.to_string_lossy().as_ref()))?;
        v.engine.Load()?;
        Ok(v)
    }
}

impl Video {
    /// Whether the picture after opening or jumping is still on its way
    fn missing(&mut self) -> bool {
        // Without this question no new pictures appear. The answer S_FALSE means that there is none.
        let mut time = 0;
        if unsafe { (Interface::vtable(&self.engine).OnVideoStreamTick)(Interface::as_raw(&self.engine), &mut time) } == S_OK {
            self.news = true;
            self.waiting = None;
        }
        self.waiting.is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
    }
    /// The current picture in the given size. Other proportions than those of the video give black borders.
    fn show(&mut self, w: u32, h: u32) -> Result<Option<usize>> {
        unsafe {
            self.missing();
            let news = std::mem::take(&mut self.news);
            let other = self.target.as_ref().is_none_or(|t| (t.0, t.1) != (w, h));
            if !news && !other && self.picture.is_some() {
                return Ok(self.picture);
            }
            if other {
                self.target = Some((w, h, image::factory()?.CreateBitmap(w, h, &GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnLoad)?));
            }
            let b = &self.target.as_ref().unwrap().2;
            self.engine.TransferVideoFrame(b, None, &RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }, None)?;
            let lock = b.Lock(&WICRect { X: 0, Y: 0, Width: w as i32, Height: h as i32 }, WICBitmapLockRead.0 as u32)?;
            let (mut size, mut data, stride) = (0, std::ptr::null_mut(), lock.GetStride()? as usize);
            lock.GetDataPointer(&mut size, &mut data)?;
            let src = std::slice::from_raw_parts(data, size as usize);
            Ok(canvas::set_picture(&mut self.picture, w, h, |out| {
                for (o, s) in out.chunks_exact_mut(w as usize * 4).zip(src.chunks(stride)) {
                    for (o, s) in o.chunks_exact_mut(4).zip(s.chunks_exact(4)) {
                        o.copy_from_slice(&[s[2], s[1], s[0], 255]);
                    }
                }
            }))
        }
    }
}

/// Size and duration of every frame in seconds
fn open_animation(data: Vec<u8>) -> std::result::Result<(Animation, Vec<f64>), String> {
    let (reader, w, h, delays) = if data.starts_with(b"RIFF") {
        let d = image_webp::WebPDecoder::new(BufReader::new(Cursor::new(data.clone()))).map_err(|e| e.to_string())?;
        let (w, h) = d.dimensions();
        (Reader::WebP(Box::new(d)), w, h, webp_delays(&data))
    } else {
        let mut d = gif_reader(&data)?;
        let mut delays = Vec::new();
        while let Some(f) = d.next_frame_info().map_err(|e| e.to_string())? {
            // Browsers show frames without a time for a tenth of a second
            delays.push(if f.delay < 2 { 0.1 } else { f.delay as f64 / 100.0 });
        }
        (Reader::Gif(Box::new(gif_reader(&data)?), After::Keep), d.width() as u32, d.height() as u32, delays)
    };
    if delays.is_empty() || w == 0 || h == 0 || w as u64 * h as u64 > 1 << 26 {
        return Err("no frames".into());
    }
    let screen = vec![0; w as usize * h as usize * 4];
    Ok((Animation { reader, w, h, at: None, screen, picture: None, data }, delays))
}
fn gif_reader(data: &[u8]) -> std::result::Result<gif::Decoder<Cursor<Vec<u8>>>, String> {
    let mut o = gif::DecodeOptions::new();
    o.set_color_output(gif::ColorOutput::RGBA);
    o.read_info(Cursor::new(data.to_vec())).map_err(|e| e.to_string())
}
/// Reads the times from the `ANMF` parts. A picture that does not move is one long frame.
fn webp_delays(data: &[u8]) -> Vec<f64> {
    let (mut at, mut out) = (12, Vec::new());
    while let Some(head) = data.get(at..at + 8) {
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if let (b"ANMF", Some(d)) = (&head[..4], data.get(at + 20..at + 23)) {
            let ms = u32::from_le_bytes([d[0], d[1], d[2], 0]);
            out.push(if ms < 11 { 0.1 } else { ms as f64 / 1000.0 });
        }
        at += 8 + size + (size & 1);
    }
    if out.is_empty() { vec![10.0] } else { out }
}

impl Animation {
    fn next(&mut self) -> std::result::Result<(), String> {
        let w = self.w as usize;
        match &mut self.reader {
            Reader::WebP(d) => {
                let mut buf = vec![0; d.output_buffer_size().ok_or("too large")?];
                if d.is_animated() { d.read_frame(&mut buf).map(drop) } else { d.read_image(&mut buf) }.map_err(|e| e.to_string())?;
                if d.has_alpha() {
                    self.screen = buf;
                } else {
                    self.screen.chunks_exact_mut(4).zip(buf.chunks_exact(3)).for_each(|(o, s)| o.copy_from_slice(&[s[0], s[1], s[2], 255]));
                }
            }
            Reader::Gif(d, after) => {
                match std::mem::replace(after, After::Keep) {
                    After::Keep => {}
                    After::Clear([x, y, fw, fh]) => (y..y + fh).for_each(|y| self.screen[(y * w + x) * 4..][..fw * 4].fill(0)),
                    After::Back(old) => self.screen = old,
                }
                let f = d.read_next_frame().map_err(|e| e.to_string())?.ok_or("end")?;
                let (x, y, fw) = (f.left as usize, f.top as usize, f.width as usize);
                // Frames may reach out of the picture
                let (cw, ch) = (fw.min(w.saturating_sub(x)), (f.height as usize).min((self.h as usize).saturating_sub(y)));
                *after = match f.dispose {
                    gif::DisposalMethod::Background => After::Clear([x.min(w), y, cw, ch]),
                    gif::DisposalMethod::Previous => After::Back(self.screen.clone()),
                    _ => After::Keep,
                };
                for (row, src) in f.buffer.chunks_exact((fw * 4).max(1)).take(ch).enumerate() {
                    let out = &mut self.screen[((y + row) * w + x.min(w)) * 4..][..cw * 4];
                    out.chunks_exact_mut(4).zip(src.chunks_exact(4)).filter(|(_, s)| s[3] != 0).for_each(|(o, s)| o.copy_from_slice(s));
                }
            }
        }
        Ok(())
    }

    fn show(&mut self, frame: usize) -> std::result::Result<Option<usize>, String> {
        if self.at == Some(frame) && self.picture.is_some() {
            return Ok(self.picture);
        }
        if self.at.is_some_and(|a| a > frame) {
            // Backwards means from the start again
            self.at = None;
            self.screen.fill(0);
            match &mut self.reader {
                Reader::Gif(d, after) => (**d, *after) = (gif_reader(&self.data)?, After::Keep),
                Reader::WebP(d) => d.reset_animation(),
            }
        }
        while self.at.is_none_or(|a| a < frame) {
            self.next()?;
            self.at = Some(self.at.map_or(0, |a| a + 1));
        }
        let screen = &self.screen;
        Ok(canvas::set_picture(&mut self.picture, self.w, self.h, |out| {
            for (o, s) in out.chunks_exact_mut(4).zip(screen.chunks_exact(4)) {
                let k = |v: u8| (v as u32 * s[3] as u32 / 255) as u8;
                o.copy_from_slice(&[k(s[0]), k(s[1]), k(s[2]), s[3]]);
            }
        }))
    }
}

fn video<R>(id: usize, f: impl FnOnce(&mut Video) -> R) -> Option<R> {
    VIDEOS.with_borrow_mut(|v| v.get_mut(id)?.as_mut().map(f))
}
fn picture(p: Option<usize>) -> Val {
    js::number(p.map_or(-1.0, |p| p as f64))
}

pub fn install(n: Val) {
    let list: &[(&str, js::Native)] = &[
        // vOpen(path): number of the video or -1
        ("vOpen", |a: &Args| {
            let v = page::own_file(&a.s(0)).and_then(|p| open(&p).map_err(|e| crate::log(&format!("video: {}", e.message()))).ok());
            Ok(picture(v.map(|v| {
                VIDEOS.with_borrow_mut(|l| {
                    l.push(Some(v));
                    l.len() - 1
                })
            })))
        }),
        // vGet(video, what)
        ("vGet", |a: &Args| {
            let what = a.i(1);
            let v = video(a.u(0) as usize, |v| unsafe {
                let missing = matches!(what, 0 | 7) && v.missing();
                let e = &v.engine;
                match what {
                    0 => e.GetReadyState().min(if missing { 1 } else { 4 }) as f64,
                    1 | 2 => {
                        let (mut w, mut h) = (0, 0);
                        _ = e.GetNativeVideoSize(Some(&mut w), Some(&mut h));
                        if what == 1 { w as f64 } else { h as f64 }
                    }
                    3 => e.GetCurrentTime(),
                    4 => e.GetDuration(),
                    5 => e.IsEnded().as_bool() as u8 as f64,
                    6 => e.GetError().is_ok() as u8 as f64,
                    _ => (missing || e.IsSeeking().as_bool()) as u8 as f64,
                }
            });
            Ok(js::number(v.unwrap_or(0.0)))
        }),
        // vSet(video, what, value)
        ("vSet", |a: &Args| {
            let (id, what, x) = (a.u(0) as usize, a.i(1), a.f(2));
            if what == 6 {
                VIDEOS.with_borrow_mut(|l| l.get_mut(id).map(Option::take));
                return Ok(js::undefined());
            }
            video(id, |v| unsafe {
                if what == 0 {
                    v.waiting = Some(Instant::now());
                }
                let e = &v.engine;
                _ = match what {
                    0 => e.SetCurrentTime(x),
                    1 => e.SetDefaultPlaybackRate(x).and_then(|_| e.SetPlaybackRate(x)),
                    2 => e.SetMuted(x != 0.0),
                    3 => e.SetVolume(x.clamp(0.0, 1.0)),
                    4 => e.Play(),
                    _ => e.Pause(),
                };
            });
            Ok(js::undefined())
        }),
        // vPicture(video, w, h): number of the picture or -1
        ("vPicture", |a: &Args| {
            let (w, h) = (a.u(1).clamp(1, 8192), a.u(2).clamp(1, 8192));
            Ok(picture(video(a.u(0) as usize, |v| v.show(w, h).ok().flatten()).flatten()))
        }),
        // aOpen(path): [number, width, height, seconds of each frame …] or null
        ("aOpen", |a: &Args| {
            let r = page::own_file(&a.s(0)).ok_or("no file".to_string()).and_then(|p| std::fs::read(p).map_err(|e| e.to_string())).and_then(open_animation);
            match r {
                Err(e) => {
                    crate::log(&format!("animation: {e}"));
                    Ok(js::null())
                }
                Ok((an, delays)) => {
                    let (w, h) = (an.w, an.h);
                    let id = ANIMATIONS.with_borrow_mut(|l| {
                        l.push(an);
                        l.len() - 1
                    });
                    js::eval(&format!("[{id},{w},{h},{}]", delays.iter().map(f64::to_string).collect::<Vec<_>>().join(",")), "animation")
                }
            }
        }),
        ("aPicture", |a: &Args| Ok(picture(ANIMATIONS.with_borrow_mut(|l| l.get_mut(a.u(0) as usize).and_then(|x| x.show(a.u(1) as usize).ok().flatten()))))),
    ];
    for (name, f) in list {
        js::set(n, name, js::function(name, *f, 0));
    }
}
