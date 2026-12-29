//! The part of the HTML canvas that wallpapers use, drawn on the processor with tiny-skia.
//!
//! JavaScript keeps the drawing state (`shim.js`). Two arrays are shared with it to avoid slow calls per number:
//! * `S`: matrix (0..6), global alpha (6), line width (7), cap (8), join (9), miter limit (10), smoothing (11)
//! * `P`: the current path in device pixels as `[op, coordinates…]`

use crate::js::{self, Args, Bytes, Val};
use crate::text;
use std::cell::RefCell;
use std::collections::HashMap;
use tiny_skia::*;

pub struct Canvas {
    pub w: u32,
    pub h: u32,
    /// Allocated with the first drawing. Many canvases only ever measure text.
    pub pm: Option<Pixmap>,
    clip: Option<Mask>,
    saved: Vec<Option<Mask>>,
}

#[derive(Default)]
struct State {
    list: Vec<Option<Canvas>>,
    gradients: Vec<(GradientKind, Vec<GradientStop>)>,
    colors: HashMap<String, Color>,
    s: Option<(js::Root, Bytes)>,
    p: Option<(js::Root, Bytes)>,
}

#[derive(Clone, Copy)]
enum GradientKind {
    Linear([f32; 4]),
    Radial([f32; 6]),
}

thread_local! {
    static ST: RefCell<State> = RefCell::default();
}

impl Canvas {
    fn pixmap(&mut self) -> &mut Pixmap {
        let (w, h) = (self.w.max(1), self.h.max(1));
        self.pm.get_or_insert_with(|| Pixmap::new(w, h).expect("canvas size"))
    }
}

/// Runs `f` with the pixels of a canvas (premultiplied RGBA).
pub fn with_pixels<R>(id: usize, f: impl FnOnce(u32, u32, &mut [u8]) -> R) -> Option<R> {
    ST.with_borrow_mut(|s| {
        let c = s.list.get_mut(id)?.as_mut()?;
        let p = c.pixmap();
        let (w, h) = (p.width(), p.height());
        Some(f(w, h, p.data_mut()))
    })
}

/// Adds a finished picture (premultiplied RGBA) and returns its number.
pub fn add_picture(w: u32, h: u32, rgba: Vec<u8>) -> Option<usize> {
    let pm = Pixmap::from_vec(rgba, IntSize::from_wh(w, h)?)?;
    ST.with_borrow_mut(|s| {
        s.list.push(Some(Canvas { w, h, pm: Some(pm), clip: None, saved: Vec::new() }));
        Some(s.list.len() - 1)
    })
}

/// Fills the picture `id` with new pixels, or makes a new one. Returns its number.
pub fn set_picture(id: &mut Option<usize>, w: u32, h: u32, fill: impl FnOnce(&mut [u8])) -> Option<usize> {
    let i = match *id {
        Some(i) => i,
        None => *id.insert(add_picture(1, 1, vec![0; 4])?),
    };
    ST.with_borrow_mut(|s| {
        let c = s.list.get_mut(i)?.as_mut()?;
        if (c.w, c.h) != (w, h) || c.pm.is_none() {
            (c.w, c.h, c.pm) = (w, h, Some(Pixmap::new(w, h)?));
        }
        fill(c.pm.as_mut()?.data_mut());
        Some(i)
    })
}

/// Frees the pixels of a canvas that will not be read again.
pub fn drop_pixels(id: usize) {
    ST.with_borrow_mut(|s| {
        if let Some(Some(c)) = s.list.get_mut(id) {
            c.pm = None;
        }
    });
}

pub fn parse_color(s: &str) -> Option<Color> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        let d: Vec<u8> = h.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
        let two = |i: usize| d[i] << 4 | d[i + 1];
        return match d.len() {
            3 => Some(Color::from_rgba8(d[0] * 17, d[1] * 17, d[2] * 17, 255)),
            4 => Some(Color::from_rgba8(d[0] * 17, d[1] * 17, d[2] * 17, d[3] * 17)),
            6 => Some(Color::from_rgba8(two(0), two(2), two(4), 255)),
            8 => Some(Color::from_rgba8(two(0), two(2), two(4), two(6))),
            _ => None,
        };
    }
    if let Some((f, a)) = s.split_once('(') {
        let v: Vec<(f32, bool)> = a.trim_end_matches(')').split([',', ' ', '/']).filter(|x| !x.is_empty()).filter_map(|x| x.trim_end_matches(['%', 'g', 'e', 'd']).parse().ok().map(|n| (n, x.ends_with('%')))).collect();
        if v.len() < 3 {
            return None;
        }
        let alpha = v.get(3).map_or(1.0, |(n, p)| if *p { n / 100.0 } else { *n }).clamp(0.0, 1.0);
        let c = |(n, p): (f32, bool)| (if p { n / 100.0 } else { n / 255.0 }).clamp(0.0, 1.0);
        return match f {
            "rgb" | "rgba" => Color::from_rgba(c(v[0]), c(v[1]), c(v[2]), alpha),
            "hsl" | "hsla" => {
                let (h, s, l) = (v[0].0.rem_euclid(360.0) / 30.0, v[1].0 / 100.0, v[2].0 / 100.0);
                let g = |n: f32| {
                    let k = (n + h) % 12.0;
                    (l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)).clamp(0.0, 1.0)
                };
                Color::from_rgba(g(0.0), g(8.0), g(4.0), alpha)
            }
            _ => None,
        };
    }
    let (r, g, b) = match s.as_str() {
        "white" => (255, 255, 255),
        "black" => (0, 0, 0),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "orange" => (255, 165, 0),
        "gray" | "grey" => (128, 128, 128),
        "transparent" => return Some(Color::TRANSPARENT),
        _ => return None,
    };
    Some(Color::from_rgba8(r, g, b, 255))
}

fn blend(op: &str) -> BlendMode {
    match op {
        "source-in" => BlendMode::SourceIn,
        "source-out" => BlendMode::SourceOut,
        "source-atop" => BlendMode::SourceAtop,
        "destination-over" => BlendMode::DestinationOver,
        "destination-in" => BlendMode::DestinationIn,
        "destination-out" => BlendMode::DestinationOut,
        "destination-atop" => BlendMode::DestinationAtop,
        "lighter" => BlendMode::Plus,
        "copy" => BlendMode::Source,
        "xor" => BlendMode::Xor,
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "overlay" => BlendMode::Overlay,
        "darken" => BlendMode::Darken,
        "lighten" => BlendMode::Lighten,
        "color-dodge" => BlendMode::ColorDodge,
        "color-burn" => BlendMode::ColorBurn,
        "hard-light" => BlendMode::HardLight,
        "soft-light" => BlendMode::SoftLight,
        "difference" => BlendMode::Difference,
        "exclusion" => BlendMode::Exclusion,
        "hue" => BlendMode::Hue,
        "saturation" => BlendMode::Saturation,
        "color" => BlendMode::Color,
        "luminosity" => BlendMode::Luminosity,
        _ => BlendMode::SourceOver,
    }
}

impl State {
    fn s(&self) -> &'static mut [f64] {
        unsafe { self.s.as_ref().map(|s| s.1.slice()).unwrap_or(&mut []) }
    }
    fn matrix(&self) -> [f32; 6] {
        let s = self.s();
        std::array::from_fn(|i| s[i] as f32)
    }
    fn path(&self, n: usize) -> Option<Path> {
        let p: &mut [f64] = unsafe { self.p.as_ref()?.1.slice() };
        let (mut b, mut i) = (PathBuilder::new(), 0);
        let p = &p[..n.min(p.len())];
        while i < p.len() {
            let f = |k: usize| p[i + k] as f32;
            match p[i] as i32 {
                0 => b.move_to(f(1), f(2)),
                1 => b.line_to(f(1), f(2)),
                2 => b.quad_to(f(1), f(2), f(3), f(4)),
                3 => b.cubic_to(f(1), f(2), f(3), f(4), f(5), f(6)),
                _ => b.close(),
            }
            i += [3, 3, 5, 7, 1][(p[i] as usize).min(4)];
        }
        b.finish()
    }
    /// `style` is a colour string or the number of a gradient.
    fn paint(&mut self, style: Val, op: &str) -> Paint<'static> {
        let alpha = self.s()[6] as f32;
        let mut p = Paint { anti_alias: true, blend_mode: blend(op), ..Default::default() };
        if js::kind(style) == js::Kind::Number {
            let m = self.matrix();
            let t = Transform::from_row(m[0], m[1], m[2], m[3], m[4], m[5]);
            if let Some((k, stops)) = self.gradients.get(js::to_f64(style) as usize) {
                let stops = stops
                    .iter()
                    .map(|g| {
                        // GradientStop hides its fields, so the alpha goes in through a rebuilt colour
                        g.clone()
                    })
                    .collect::<Vec<_>>();
                let sh = match *k {
                    GradientKind::Linear(q) => LinearGradient::new(Point::from_xy(q[0], q[1]), Point::from_xy(q[2], q[3]), stops, SpreadMode::Pad, t),
                    GradientKind::Radial(q) => RadialGradient::new(Point::from_xy(q[0], q[1]), q[2], Point::from_xy(q[3], q[4]), q[5], stops, SpreadMode::Pad, t),
                };
                if let Some(mut sh) = sh {
                    sh.apply_opacity(alpha);
                    p.shader = sh;
                }
            }
            return p;
        }
        let mut c = self.color(&js::to_string(style));
        c.apply_opacity(alpha);
        p.set_color(c);
        p
    }
    fn color(&mut self, s: &str) -> Color {
        if let Some(c) = self.colors.get(s) {
            return *c;
        }
        let c = parse_color(s).unwrap_or(Color::BLACK);
        if self.colors.len() > 4000 {
            self.colors.clear();
        }
        self.colors.insert(s.into(), c);
        c
    }
    fn canvas(&mut self, id: usize) -> Result<&mut Canvas, String> {
        self.list.get_mut(id).and_then(|c| c.as_mut()).ok_or_else(|| "no such canvas".to_string())
    }
}

/// Averages 2 x 2 pixels. Used before strong reductions, so that nothing flickers or gets lost.
fn halve(p: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let (w2, h2) = ((w / 2).max(1), (h / 2).max(1));
    let s = p.data();
    let mut out = vec![0u8; w2 * h2 * 4];
    for y in 0..h2 {
        let (a, b) = (y * 2 * w * 4, (y * 2 + 1).min(h - 1) * w * 4);
        for x in 0..w2 {
            let (l, r) = (x * 8, (x * 2 + 1).min(w - 1) * 4);
            for c in 0..4 {
                out[(y * w2 + x) * 4 + c] = ((s[a + l + c] as u32 + s[a + r + c] as u32 + s[b + l + c] as u32 + s[b + r + c] as u32 + 2) / 4) as u8;
            }
        }
    }
    Pixmap::from_vec(out, IntSize::from_wh(w2 as u32, h2 as u32)?)
}

fn new(a: &Args) -> Result<Val, String> {
    let id = ST.with_borrow_mut(|s| {
        s.list.push(Some(Canvas { w: a.u(0), h: a.u(1), pm: None, clip: None, saved: Vec::new() }));
        s.list.len() - 1
    });
    Ok(js::number(id as f64))
}
fn size(a: &Args) -> Result<Val, String> {
    ST.with_borrow_mut(|s| {
        let c = s.canvas(a.u(0) as usize)?;
        *c = Canvas { w: a.u(1), h: a.u(2), pm: None, clip: None, saved: Vec::new() };
        Ok(js::undefined())
    })
}
fn regs(a: &Args) -> Result<Val, String> {
    let g = |i| a.bytes(i).map(|b| (js::Root::new(a.get(i)), b));
    ST.with_borrow_mut(|s| {
        s.s = g(0);
        s.p = g(1);
    });
    Ok(js::undefined())
}

/// fill(id, n, style, op, rule)
fn fill(a: &Args) -> Result<Val, String> {
    let op = a.s(3);
    ST.with_borrow_mut(|s| {
        let Some(path) = s.path(a.u(1) as usize) else { return Ok(js::undefined()) };
        let paint = s.paint(a.get(2), &op);
        let rule = if a.b(4) { FillRule::EvenOdd } else { FillRule::Winding };
        let c = s.canvas(a.u(0) as usize)?;
        c.pixmap();
        // The path is already in device pixels
        c.pm.as_mut().unwrap().fill_path(&path, &paint, rule, Transform::identity(), c.clip.as_ref());
        Ok(js::undefined())
    })
}
/// stroke(id, n, style, op)
fn stroke(a: &Args) -> Result<Val, String> {
    let op = a.s(3);
    ST.with_borrow_mut(|s| {
        let m = s.matrix();
        let t = Transform::from_row(m[0], m[1], m[2], m[3], m[4], m[5]);
        let Some(path) = s.path(a.u(1) as usize).and_then(|p| p.transform(t.invert()?)) else { return Ok(js::undefined()) };
        let paint = s.paint(a.get(2), &op);
        let q = s.s();
        let st = Stroke {
            width: q[7] as f32,
            line_cap: [LineCap::Butt, LineCap::Round, LineCap::Square][(q[8] as usize).min(2)],
            line_join: [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel][(q[9] as usize).min(2)],
            miter_limit: q[10] as f32,
            dash: None,
        };
        let c = s.canvas(a.u(0) as usize)?;
        c.pixmap();
        c.pm.as_mut().unwrap().stroke_path(&path, &paint, &st, t, c.clip.as_ref());
        Ok(js::undefined())
    })
}
/// rect(id, x, y, w, h, style, op); without a style the area is cleared
fn rect(a: &Args) -> Result<Val, String> {
    let (clear, op) = (a.is_nullish(5), a.s(6));
    ST.with_borrow_mut(|s| {
        let m = s.matrix();
        let t = Transform::from_row(m[0], m[1], m[2], m[3], m[4], m[5]);
        let (mut x, mut y, mut w, mut h) = (a.f32(1), a.f32(2), a.f32(3), a.f32(4));
        if w < 0.0 {
            (x, w) = (x + w, -w);
        }
        if h < 0.0 {
            (y, h) = (y + h, -h);
        }
        let paint = if clear { Paint { blend_mode: BlendMode::Clear, anti_alias: true, ..Default::default() } } else { s.paint(a.get(5), &op) };
        let c = s.canvas(a.u(0) as usize)?;
        let all = t.is_identity() && x <= 0.0 && y <= 0.0 && x + w >= c.w as f32 && y + h >= c.h as f32 && c.clip.is_none();
        if clear && all {
            if let Some(p) = &mut c.pm {
                p.data_mut().fill(0);
            }
            return Ok(js::undefined());
        }
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            c.pixmap();
            c.pm.as_mut().unwrap().fill_rect(r, &paint, t, c.clip.as_ref());
        }
        Ok(js::undefined())
    })
}
/// clip(id, n): narrows the clip; clip(id, -1) saves it, clip(id, -2) brings the saved one back
fn clip(a: &Args) -> Result<Val, String> {
    let n = a.i(1);
    ST.with_borrow_mut(|s| {
        let path = if n >= 0 { s.path(n as usize) } else { None };
        let c = s.canvas(a.u(0) as usize)?;
        match n {
            -1 => c.saved.push(c.clip.clone()),
            -2 => {
                if let Some(m) = c.saved.pop() {
                    c.clip = m;
                }
            }
            _ => match (path, &mut c.clip) {
                (Some(p), Some(m)) => m.intersect_path(&p, FillRule::Winding, true, Transform::identity()),
                (p, m) => {
                    let mut q = Mask::new(c.w.max(1), c.h.max(1)).ok_or("clip size")?;
                    if let Some(p) = p {
                        q.fill_path(&p, FillRule::Winding, true, Transform::identity());
                    }
                    *m = Some(q);
                }
            },
        }
        Ok(js::undefined())
    })
}
/// text(id, string, x, y, font, align, baseline, style, op)
fn text(a: &Args) -> Result<Val, String> {
    let (m, mut color) = ST.with_borrow_mut(|s| {
        let c = if js::kind(a.get(7)) == js::Kind::Number { Color::WHITE } else { s.color(&a.s(7)) };
        (s.matrix(), c)
    });
    let masks = text::draw(&a.s(4), &a.s(1), a.f32(2), a.f32(3), &a.s(5), &a.s(6), m, text::brightness(color.red(), color.green(), color.blue()));
    let op = a.s(8);
    ST.with_borrow_mut(|s| {
        color.apply_opacity(s.s()[6] as f32);
        let c = s.canvas(a.u(0) as usize)?;
        c.pixmap();
        for q in masks {
            // Only the part inside the canvas
            let (x0, y0) = (q.x.max(0), q.y.max(0));
            let (x1, y1) = ((q.x + q.w as i32).min(c.w as i32), (q.y + q.h as i32).min(c.h as i32));
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let mut p = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32).ok_or("text size")?;
            let k = [color.red() * color.alpha(), color.green() * color.alpha(), color.blue() * color.alpha(), color.alpha()];
            for (o, d) in p.data_mut().chunks_exact_mut(4).enumerate() {
                let (x, y) = (o as i32 % (x1 - x0) + x0 - q.x, o as i32 / (x1 - x0) + y0 - q.y);
                let v = q.a[y as usize * q.w + x as usize] as f32;
                if v > 0.0 {
                    for i in 0..4 {
                        d[i] = (k[i] * v + 0.5) as u8;
                    }
                }
            }
            let paint = PixmapPaint { opacity: 1.0, blend_mode: blend(&op), quality: FilterQuality::Nearest };
            c.pm.as_mut().unwrap().draw_pixmap(x0, y0, p.as_ref(), &paint, Transform::identity(), c.clip.as_ref());
        }
        Ok(js::undefined())
    })
}
/// measure(string, font, align, baseline, out: Float64Array(7))
fn measure(a: &Args) -> Result<Val, String> {
    let m = text::measure(&a.s(1), &a.s(0), &a.s(2), &a.s(3));
    if let Some(b) = a.bytes(4) {
        let o: &mut [f64] = unsafe { b.slice() };
        for (d, v) in o.iter_mut().zip([m.width, m.left, m.right, m.ascent, m.descent, m.font_ascent, m.font_descent]) {
            *d = v as f64;
        }
    }
    Ok(js::undefined())
}
/// image(id, source, sx, sy, sw, sh, dx, dy, dw, dh, op)
fn image(a: &Args) -> Result<Val, String> {
    let op = a.s(10);
    let (id, src) = (a.u(0) as usize, a.u(1) as usize);
    ST.with_borrow_mut(|s| {
        let m = s.matrix();
        let (alpha, smooth) = (s.s()[6] as f32, s.s()[11] != 0.0);
        // Take the picture out, so that source and target can be the same table
        let Some(mut pic) = s.canvas(src)?.pm.take() else { return Ok(js::undefined()) };
        let v: [f32; 8] = std::array::from_fn(|i| a.f32(i + 2));
        let [mut sx, mut sy, mut sw, mut sh, dx, dy, dw, dh] = v;
        let mut original = None;
        if sw > 0.0 && sh > 0.0 && dw != 0.0 && dh != 0.0 {
            let scale = |sw: f32, sh: f32| ((dw / sw).abs() * m[0].hypot(m[1])).max((dh / sh).abs() * m[2].hypot(m[3]));
            while smooth && scale(sw, sh) < 0.5 && pic.width() > 1 && pic.height() > 1 {
                let Some(q) = halve(&pic) else { break };
                original.get_or_insert(std::mem::replace(&mut pic, q));
                (sx, sy, sw, sh) = (sx / 2.0, sy / 2.0, sw / 2.0, sh / 2.0);
            }
            let to = Transform::from_row(m[0], m[1], m[2], m[3], m[4], m[5]);
            let place = to.pre_concat(Transform::from_row(dw / sw, 0.0, 0.0, dh / sh, dx - sx * dw / sw, dy - sy * dh / sh));
            let q = if smooth && !(place.sx == 1.0 && place.sy == 1.0 && place.kx == 0.0) { FilterQuality::Bilinear } else { FilterQuality::Nearest };
            let paint = Paint { shader: Pattern::new(pic.as_ref(), SpreadMode::Pad, q, alpha, place), blend_mode: blend(&op), anti_alias: false, ..Default::default() };
            let c = s.canvas(id)?;
            c.pixmap();
            if let Some(r) = Rect::from_xywh(dx.min(dx + dw), dy.min(dy + dh), dw.abs(), dh.abs()) {
                c.pm.as_mut().unwrap().fill_rect(r, &paint, to, c.clip.as_ref());
            }
        }
        if src != id {
            s.canvas(src)?.pm = Some(original.unwrap_or(pic));
        }
        Ok(js::undefined())
    })
}
/// read(id, x, y, w, h, bytes) and write(…): pixels without premultiplied alpha
fn read(a: &Args) -> Result<Val, String> {
    let (x, y, w, h) = (a.i(1), a.i(2), a.i(3), a.i(4));
    let out: &mut [u8] = unsafe { a.bytes(5).ok_or("pixel array missing")?.slice() };
    with_pixels(a.u(0) as usize, |cw, ch, p| {
        for j in 0..h {
            for i in 0..w {
                let (sx, sy, o) = (x + i, y + j, ((j * w + i) * 4) as usize);
                if sx < 0 || sy < 0 || sx >= cw as i32 || sy >= ch as i32 {
                    continue;
                }
                let q = (sy as usize * cw as usize + sx as usize) * 4;
                let a = p[q + 3] as u32;
                match a {
                    0 => {}
                    255 => out[o..o + 4].copy_from_slice(&p[q..q + 4]),
                    _ => {
                        for c in 0..3 {
                            out[o + c] = ((p[q + c] as u32 * 255 + a / 2) / a).min(255) as u8;
                        }
                        out[o + 3] = a as u8;
                    }
                }
            }
        }
    });
    Ok(js::undefined())
}
fn write(a: &Args) -> Result<Val, String> {
    let (x, y, w, h) = (a.i(1), a.i(2), a.i(3), a.i(4));
    let src: &mut [u8] = unsafe { a.bytes(5).ok_or("pixel array missing")?.slice() };
    with_pixels(a.u(0) as usize, |cw, ch, p| {
        for j in 0..h {
            for i in 0..w {
                let (dx, dy, o) = (x + i, y + j, ((j * w + i) * 4) as usize);
                if dx < 0 || dy < 0 || dx >= cw as i32 || dy >= ch as i32 {
                    continue;
                }
                let q = (dy as usize * cw as usize + dx as usize) * 4;
                let a = src[o + 3] as u32;
                for c in 0..3 {
                    p[q + c] = ((src[o + c] as u32 * a + 127) / 255) as u8;
                }
                p[q + 3] = a as u8;
            }
        }
    });
    Ok(js::undefined())
}
/// gradient(kind, numbers…) returns its number; stop(gradient, offset, colour)
fn gradient(a: &Args) -> Result<Val, String> {
    let f = |i| a.f32(i);
    let k = if a.i(0) == 0 { GradientKind::Linear([f(1), f(2), f(3), f(4)]) } else { GradientKind::Radial([f(1), f(2), f(3), f(4), f(5), f(6)]) };
    ST.with_borrow_mut(|s| {
        s.gradients.push((k, Vec::new()));
        Ok(js::number(s.gradients.len() as f64 - 1.0))
    })
}
fn stop(a: &Args) -> Result<Val, String> {
    let c = a.s(2);
    ST.with_borrow_mut(|s| {
        let c = s.color(&c);
        if let Some(g) = s.gradients.get_mut(a.u(0) as usize) {
            g.1.push(GradientStop::new(a.f32(1), c));
        }
        Ok(js::undefined())
    })
}

pub fn install(n: Val) {
    let list: [(&str, js::Native); 15] = [
        ("cNew", new),
        ("cSize", size),
        ("cRegs", regs),
        ("cFill", fill),
        ("cStroke", stroke),
        ("cRect", rect),
        ("cClip", clip),
        ("cText", text),
        ("cMeasure", measure),
        ("cImage", image),
        ("cRead", read),
        ("cWrite", write),
        ("cGradient", gradient),
        ("cStop", stop),
        ("cDrop", |a| {
            drop_pixels(a.u(0) as usize);
            Ok(js::undefined())
        }),
    ];
    for (name, f) in list {
        js::set(n, name, js::function(name, f, 0));
    }
}

/// Forgets everything that belongs to the page.
pub fn reset() {
    ST.take();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        let c = |s: &str| parse_color(s).map(|c| c.to_color_u8()).map(|c| [c.red(), c.green(), c.blue(), c.alpha()]);
        assert_eq!(c("#fff"), Some([255, 255, 255, 255]));
        assert_eq!(c("#10203040"), Some([16, 32, 48, 64]));
        assert_eq!(c("rgba(10, 20,30, 0.5)"), Some([10, 20, 30, 128]));
        assert_eq!(c("hsl(120, 100%, 50%)"), Some([0, 255, 0, 255]));
        assert_eq!(c("kein"), None);
    }
}
