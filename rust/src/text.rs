//! Text through DirectWrite: the same glyph shapes and font fallback a browser on Windows uses.

use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::LOGFONTW;
use windows::core::{BOOL, HSTRING, IUnknown, PCWSTR, Ref, Result, implement, w};

/// A parsed CSS `font` value with an installed family.
#[derive(Clone)]
pub struct Font {
    pub size: f32,
    format: IDWriteTextFormat,
    /// Ascent and descent as shares of the font size. `em_*` add up to 1, like the browser's `middle` baseline needs it.
    ascent: f32,
    descent: f32,
    em_ascent: f32,
    em_descent: f32,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Metrics {
    pub width: f32,
    pub left: f32,
    pub right: f32,
    pub ascent: f32,
    pub descent: f32,
    pub font_ascent: f32,
    pub font_descent: f32,
}

/// Coverage of drawn text, positioned in pixels.
pub struct Mask {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub a: Vec<u8>,
}

struct Run {
    face: IDWriteFontFace,
    em: f32,
    glyphs: Vec<u16>,
    advances: Vec<f32>,
    offsets: Vec<DWRITE_GLYPH_OFFSET>,
    sideways: BOOL,
    bidi: u32,
    x: f32,
}

struct Dw {
    factory: IDWriteFactory2,
    interop: IDWriteGdiInterop,
    fonts: HashMap<String, Font>,
}

thread_local! {
    static DW: RefCell<Option<Dw>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Dw) -> R) -> R {
    DW.with_borrow_mut(|d| {
        f(d.get_or_insert_with(|| unsafe {
            // An isolated factory would load its own font cache, the shared one keeps the memory outside the process.
            let factory: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DirectWrite");
            let interop = factory.GetGdiInterop().expect("DirectWrite GDI interop");
            Dw { factory, interop, fonts: HashMap::new() }
        }))
    })
}

/// Splits `bold 12px "Cascadia Mono", monospace` into (italic, weight, size, families).
fn parse(css: &str) -> (bool, Option<i32>, f32, Vec<String>) {
    let (mut italic, mut weight, mut size, mut families) = (false, None, 10.0, String::new());
    let mut rest = css.trim();
    while !rest.is_empty() {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..end];
        rest = rest[end..].trim_start();
        if let Some(px) = word.split('/').next().and_then(|q| q.strip_suffix("px")).and_then(|q| q.parse::<f32>().ok()) {
            size = px;
            families = rest.to_string();
            break;
        }
        match word {
            "italic" | "oblique" => italic = true,
            "bold" => weight = Some(700),
            "normal" => {}
            _ => weight = word.parse().ok().or(weight),
        }
    }
    let list = families.split(',').map(|f| f.trim().trim_matches(['"', '\'']).to_string()).filter(|f| !f.is_empty()).collect();
    (italic, weight, size, list)
}

fn generic(name: &str) -> &str {
    match name {
        "monospace" | "ui-monospace" => "Consolas",
        "sans-serif" => "Arial",
        "system-ui" | "ui-sans-serif" => "Segoe UI",
        "serif" => "Times New Roman",
        "cursive" => "Comic Sans MS",
        "fantasy" => "Impact",
        n => n,
    }
}

impl Dw {
    fn find(&self, name: &str) -> Option<IDWriteFont> {
        unsafe {
            let mut col = None;
            self.factory.GetSystemFontCollection(&mut col, false).ok()?;
            let (col, mut i, mut ok) = (col?, 0, BOOL(0));
            col.FindFamilyName(&HSTRING::from(name), &mut i, &mut ok).ok()?;
            if ok.as_bool() {
                return col.GetFontFamily(i).ok()?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL).ok();
            }
            // "Arial Black" or "Segoe UI Black" are weights of a family for DirectWrite, but GDI knows them as names
            let mut lf = LOGFONTW { lfHeight: -20, ..Default::default() };
            for (d, c) in lf.lfFaceName.iter_mut().take(31).zip(name.encode_utf16()) {
                *d = c;
            }
            let f = self.interop.CreateFontFromLOGFONT(&lf).ok()?;
            let mut names = None;
            f.GetInformationalStrings(DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES, &mut names, &mut ok).ok()?;
            let mut buf = [0u16; 128];
            names?.GetString(0, &mut buf).ok()?;
            let got = String::from_utf16_lossy(&buf);
            got.trim_end_matches('\0').eq_ignore_ascii_case(name).then_some(f)
        }
    }

    fn font(&mut self, css: &str) -> Font {
        if let Some(f) = self.fonts.get(css) {
            return f.clone();
        }
        let (italic, weight, size, families) = parse(css);
        let found = families.iter().find_map(|n| self.find(generic(n)).map(|f| (f, n))).or_else(|| self.find("Segoe UI").map(|f| (f, &families[0])));
        let font = unsafe {
            let (font, _) = found.expect("no usable font");
            let mut names = [0u16; 128];
            font.GetFontFamily().and_then(|f| f.GetFamilyNames()).and_then(|n| n.GetString(0, &mut names)).ok();
            let own = font.GetWeight();
            let weight = match weight {
                Some(q) if own == DWRITE_FONT_WEIGHT_NORMAL => DWRITE_FONT_WEIGHT(q),
                _ => own,
            };
            let style = if italic { DWRITE_FONT_STYLE_ITALIC } else { font.GetStyle() };
            let format = self.factory.CreateTextFormat(PCWSTR(names.as_ptr()), None, weight, style, font.GetStretch(), size.max(0.01), w!("en-US")).expect("text format");
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok();
            let mut m = DWRITE_FONT_METRICS::default();
            font.GetMetrics(&mut m);
            let em = m.designUnitsPerEm as f32;
            let mut own = (m.ascent as f32 / em, m.descent as f32 / em);
            let (mut a, mut d) = own;
            if let Some((ta, td, wanted)) = font.CreateFontFace().ok().and_then(|f| typo(&f)) {
                (a, d) = (ta / em, td / em);
                if wanted {
                    own = (a, d);
                }
            }
            let (ascent, descent) = own;
            Font { size, format, ascent, descent, em_ascent: a / (a + d), em_descent: d / (a + d) }
        };
        if self.fonts.len() > 200 {
            self.fonts.clear();
        }
        self.fonts.insert(css.into(), font.clone());
        font
    }

    fn runs(&self, font: &Font, text: &str) -> Result<(Vec<Run>, f32)> {
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self.factory.CreateTextLayout(&t, &font.format, 1e6, 1e6)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let out = std::rc::Rc::new(RefCell::new(Vec::new()));
            let r: IDWriteTextRenderer = Collector { out: out.clone() }.into();
            layout.Draw(None, &r, 0.0, 0.0)?;
            Ok((out.take(), m.widthIncludingTrailingWhitespace))
        }
    }
}

/// OS/2 typographic ascender and descender, both positive, in font units, and whether the font wants them for its lines.
fn typo(face: &IDWriteFontFace) -> Option<(f32, f32, bool)> {
    unsafe {
        let (mut p, mut n, mut cx, mut ok) = (std::ptr::null_mut(), 0, std::ptr::null_mut(), BOOL(0));
        face.TryGetFontTable(u32::from_le_bytes(*b"OS/2"), &mut p, &mut n, &mut cx, &mut ok).ok()?;
        let r = (ok.as_bool() && n >= 72).then(|| {
            let b = std::slice::from_raw_parts(p as *const u8, n as usize);
            (i16::from_be_bytes([b[68], b[69]]) as f32, -(i16::from_be_bytes([b[70], b[71]]) as f32), b[63] & 0x80 != 0)
        });
        face.ReleaseFontTable(cx);
        r.filter(|(a, d, _)| *a > 0.0 && a + d > 0.0)
    }
}

#[implement(IDWriteTextRenderer)]
struct Collector {
    out: std::rc::Rc<RefCell<Vec<Run>>>,
}

#[allow(non_snake_case)]
impl IDWritePixelSnapping_Impl for Collector_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> {
        Ok(BOOL(1))
    }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, t: *mut DWRITE_MATRIX) -> Result<()> {
        unsafe { *t = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> {
        Ok(1.0)
    }
}

#[allow(non_snake_case)]
impl IDWriteTextRenderer_Impl for Collector_Impl {
    fn DrawGlyphRun(&self, _: *const core::ffi::c_void, x: f32, _: f32, _: DWRITE_MEASURING_MODE, run: *const DWRITE_GLYPH_RUN, _: *const DWRITE_GLYPH_RUN_DESCRIPTION, _: Ref<IUnknown>) -> Result<()> {
        unsafe {
            let r = &*run;
            let n = r.glyphCount as usize;
            let copy = |p: *const f32| if p.is_null() { vec![0.0; n] } else { std::slice::from_raw_parts(p, n).to_vec() };
            if let (Some(face), true) = (&*r.fontFace, n > 0) {
                self.out.borrow_mut().push(Run {
                    face: face.clone(),
                    em: r.fontEmSize,
                    glyphs: std::slice::from_raw_parts(r.glyphIndices, n).to_vec(),
                    advances: copy(r.glyphAdvances),
                    offsets: if r.glyphOffsets.is_null() { vec![Default::default(); n] } else { std::slice::from_raw_parts(r.glyphOffsets, n).to_vec() },
                    sideways: r.isSideways,
                    bidi: r.bidiLevel,
                    x,
                });
            }
        }
        Ok(())
    }
    fn DrawUnderline(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: Ref<IDWriteInlineObject>, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
}

/// Correction of the coverage for a text colour of the given brightness, the way Skia (Chrome, Edge) does it: edges are mixed as
/// if light added up, on a background that is assumed to be the opposite of the text.
fn correction(brightness: u8) -> &'static [u8; 256] {
    static LUT: std::sync::OnceLock<[[u8; 256]; 8]> = std::sync::OnceLock::new();
    let all = LUT.get_or_init(|| {
        std::array::from_fn(|k| {
            let src = (k << 5 | k << 2 | k >> 1) as f32 / 255.0;
            let dst = 1.0 - src;
            let (lin, back) = (to_linear(src), to_linear(dst));
            // Dark text gets some more weight
            let contrast = 0.5 * back;
            std::array::from_fn(|i| {
                let a = i as f32 / 255.0;
                let a = a + (1.0 - a) * contrast * a;
                let out = if (dst - src).abs() < 1.0 / 256.0 { a } else { (from_linear(lin * a + back * (1.0 - a)) - dst) / (src - dst) };
                (out * 255.0 + 0.5) as u8
            })
        })
    });
    &all[brightness as usize >> 5]
}
fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn from_linear(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
/// Perceived brightness of a colour (0..1 per part)
pub fn brightness(r: f32, g: f32, b: f32) -> u8 {
    (from_linear(to_linear(r) * 0.2126 + to_linear(g) * 0.7152 + to_linear(b) * 0.0722) * 255.0 + 0.5) as u8
}

fn analyse(dw: &Dw, r: &Run, m: [f32; 6], x: f32, y: f32) -> Option<Mask> {
    unsafe {
        let run = DWRITE_GLYPH_RUN {
            fontFace: std::mem::ManuallyDrop::new(Some(r.face.clone())),
            fontEmSize: r.em,
            glyphCount: r.glyphs.len() as u32,
            glyphIndices: r.glyphs.as_ptr(),
            glyphAdvances: r.advances.as_ptr(),
            glyphOffsets: r.offsets.as_ptr(),
            isSideways: r.sideways,
            bidiLevel: r.bidi,
        };
        let t = DWRITE_MATRIX { m11: m[0], m12: m[1], m21: m[2], m22: m[3], dx: m[4], dy: m[5] };
        let a = dw.factory.CreateGlyphRunAnalysis(&run, Some(&t), DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_MEASURING_MODE_NATURAL, DWRITE_GRID_FIT_MODE_DEFAULT, DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE, x, y);
        drop(std::mem::ManuallyDrop::into_inner(run.fontFace));
        let a = a.ok()?;
        let b: RECT = a.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1).ok()?;
        let (w, h) = ((b.right - b.left).max(0) as usize, (b.bottom - b.top).max(0) as usize);
        if w == 0 || h == 0 || w * h > 64 << 20 {
            return None;
        }
        // Three samples per pixel, averaged: this is how browsers get grey edges on Windows
        let mut buf = vec![0u8; w * h * 3];
        a.CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &b, &mut buf).ok()?;
        let a = buf.chunks_exact(3).map(|p| ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 3) as u8).collect();
        Some(Mask { x: b.left, y: b.top, w, h, a })
    }
}

/// Vertical distance from the given CSS baseline to the alphabetic baseline.
fn baseline(f: &Font, name: &str) -> f32 {
    f.size
        * match name {
            "middle" => (f.em_ascent - f.em_descent) / 2.0,
            "top" => f.em_ascent,
            "bottom" | "ideographic" => -f.em_descent,
            "hanging" => f.ascent * 0.8,
            _ => 0.0,
        }
}

/// Draws text at (x, y) under the matrix `m` and returns its coverage, one mask per run of a font.
/// `light` is the brightness of its colour.
#[allow(clippy::too_many_arguments)]
pub fn draw(css: &str, text: &str, x: f32, y: f32, align: &str, base: &str, m: [f32; 6], light: u8) -> Vec<Mask> {
    with(|dw| {
        let font = dw.font(css);
        let Ok((runs, width)) = dw.runs(&font, text) else { return Vec::new() };
        let x = x - match align {
            "center" => width / 2.0,
            "right" | "end" => width,
            _ => 0.0,
        };
        let mut y = y + baseline(&font, base);
        let upright = m[1] == 0.0 && m[2] == 0.0 && m[3] > 0.0;
        // Straight text sits on whole pixels vertically and on quarters of a pixel horizontally, as in browsers
        let snap = |v: f32| if upright && m[0] > 0.0 { (((v * m[0] + m[4]) * 4.0 + 0.5).floor() / 4.0 - m[4]) / m[0] } else { v };
        if upright {
            y = ((y * m[3] + m[5]).round() - m[5]) / m[3];
        }
        let lut = correction(light);
        let mut out: Vec<Mask> = runs.iter().filter_map(|r| analyse(dw, r, m, snap(x + r.x), y)).collect();
        for q in &mut out {
            q.a.iter_mut().for_each(|a| *a = lut[*a as usize]);
        }
        out
    })
}

pub fn measure(css: &str, text: &str, align: &str, base: &str) -> Metrics {
    with(|dw| {
        let font = dw.font(css);
        let Ok((runs, width)) = dw.runs(&font, text) else { return Metrics::default() };
        let off = baseline(&font, base);
        let x0 = match align {
            "center" => -width / 2.0,
            "right" | "end" => -width,
            _ => 0.0,
        };
        let mut b: Option<[f32; 4]> = None;
        for r in &runs {
            if let Some(q) = analyse(dw, r, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], r.x, 0.0) {
                let n = [q.x as f32 + x0, q.y as f32 + off, (q.x + q.w as i32) as f32 + x0, (q.y + q.h as i32) as f32 + off];
                b = Some(b.map_or(n, |o| [o[0].min(n[0]), o[1].min(n[1]), o[2].max(n[2]), o[3].max(n[3])]));
            }
        }
        let b = b.unwrap_or_default();
        Metrics {
            width,
            left: -b[0],
            right: b[2],
            ascent: -b[1],
            descent: b[3],
            font_ascent: (font.ascent * font.size).round() - off,
            font_descent: (font.descent * font.size).round() + off,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_fonts() {
        let (i, w, s, f) = parse("italic 900 100px \"Segoe UI Black\", Inter, sans-serif");
        assert_eq!((i, w, s), (true, Some(900), 100.0));
        assert_eq!(f, ["Segoe UI Black", "Inter", "sans-serif"]);
        assert_eq!(parse("12.5px Consolas").2, 12.5);
    }

    #[test]
    fn monospaced_width_and_ink() {
        let f = "20px Consolas";
        let one = measure(f, "M", "left", "alphabetic");
        let ten = measure(f, "MMMMMMMMMM", "left", "alphabetic");
        assert!((ten.width - one.width * 10.0).abs() < 0.01);
        assert!(one.ascent > 10.0 && one.ascent < 16.0, "{one:?}");
        let m = draw(f, "M", 0.0, 20.0, "left", "alphabetic", [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 255);
        assert_eq!(m.len(), 1);
        assert!(m[0].a.iter().any(|a| *a > 200));
    }

    #[test]
    fn edges_as_in_the_browser() {
        // Pairs measured in Chrome 160 with white text
        for (raw, seen) in [(1, 13), (28, 93), (85, 156), (128, 188), (198, 228), (241, 249), (255, 255)] {
            assert!((correction(255)[raw] as i32 - seen).abs() <= 1, "{raw}: {}", correction(255)[raw]);
        }
        assert_eq!(correction(0)[0], 0);
        assert_eq!(correction(0)[255], 255);
    }

    #[test]
    fn missing_glyphs_come_from_another_font() {
        // Katakana is in no monospaced Latin font
        let m = draw("15px Consolas", "\u{ff71}", 0.0, 20.0, "left", "alphabetic", [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 255);
        assert!(m.iter().any(|q| q.a.iter().any(|a| *a > 100)));
    }
}
#[cfg(test)]
#[test]
#[ignore = "prints glyphs to compare them with a browser"]
fn print_glyphs() {
    for (f, c, w, h) in [("9px \"Cascadia Mono\"", "|", 5, 11), ("9px \"Cascadia Mono\"", "H", 5, 11), ("14px \"Cascadia Mono\"", "H", 8, 17), ("14px \"Cascadia Mono\"", "|", 8, 17), ("32px \"Cascadia Mono\"", "e", 19, 38)] {
        println!("{f} {c} {:?}", measure(f, c, "center", "middle"));
        let mut p = vec![0u8; w * h];
        for m in draw(f, c, w as f32 / 2.0, h as f32 / 2.0 + 0.5, "center", "middle", [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 255) {
            for (i, a) in m.a.iter().enumerate() {
                let (x, y) = (m.x + (i % m.w) as i32, m.y + (i / m.w) as i32);
                if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                    p[y as usize * w + x as usize] = *a;
                }
            }
        }
        if h < 20 {
            p.chunks(w).for_each(|l| println!("{}", l.iter().map(|v| format!("{v:4}")).collect::<String>()));
        }
        println!("sum {}", p.iter().map(|v| *v as u32).sum::<u32>());
    }
}
