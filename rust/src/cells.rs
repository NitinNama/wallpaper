//! Turns small pictures (2 x 4 pixels per cell) into characters: the character whose shape fits best wins.
//!
//! The same search as in `cells.js` and `deep.js`, which is the most expensive part of many wallpapers.

use crate::js::{self, Args, Bytes, Val};
use crate::text;
use std::cell::RefCell;
use std::rc::Rc;

const CH: &str = " .`'\",:;-_~^=+*<>/\\|()[]{}icvlrxzsoeantujJLTYVXCOUAHKNZS0Q8&%B@#MW$";
const BAYER: [usize; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

struct Shape {
    code: u32,
    /// Coverage in 2 x 4 fields and their mean
    v: [f32; 8],
    m: f32,
}

pub struct Set {
    id: (usize, usize),
    shapes: Vec<Shape>,
    /// Brightness pattern (24 bits) and the found shape + 1. A small table is enough, few patterns are alive at a time.
    cache: Vec<u32>,
}

impl Set {
    fn new(cw: usize, ch: usize) -> Set {
        let (w, h) = (cw * 4, ch * 4);
        let font = format!("{}px \"Cascadia Mono\", Consolas, \"DejaVu Sans Mono\", monospace", h as f32 / 1.18);
        let mut max = 0f32;
        let mut shapes: Vec<Shape> = CH
            .chars()
            .map(|c| {
                let mut v = [0f32; 8];
                for q in text::draw(&font, c.encode_utf8(&mut [0; 4]), w as f32 / 2.0, h as f32 / 2.0, "center", "middle", [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 255) {
                    for (i, a) in q.a.iter().enumerate() {
                        let (x, y) = (q.x + (i % q.w) as i32, q.y + (i / q.w) as i32);
                        if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                            v[(y as usize * 4 / h).min(3) * 2 + (x as usize * 2 >= w) as usize] += *a as f32 / 255.0;
                        }
                    }
                }
                v.iter_mut().for_each(|v| *v /= (w * h / 8) as f32);
                let m = v.iter().sum::<f32>() / 8.0;
                max = max.max(m);
                Shape { code: c as u32, v, m }
            })
            .collect();
        for s in &mut shapes {
            s.v.iter_mut().for_each(|v| *v /= max);
            s.m /= max;
        }
        Set { id: (cw, ch), shapes, cache: vec![0; 1 << 15] }
    }

    fn find(&mut self, key: u32, from: usize) -> u32 {
        let slot = (key.wrapping_mul(0x9e37_79b1) >> 17) as usize;
        let c = self.cache[slot];
        if c >> 8 == key {
            return self.shapes[(c & 255) as usize].code;
        }
        let lv: [f32; 8] = std::array::from_fn(|i| (key >> (i * 3) & 7) as f32 / 7.0);
        let m = lv.iter().sum::<f32>() / 8.0;
        let (mut best, mut dist) = (from, f32::MAX);
        for (i, s) in self.shapes.iter().enumerate().skip(from) {
            let d = (s.m - m) * (s.m - m) * 10.0 + s.v.iter().zip(&lv).map(|(a, b)| (a - b) * (a - b)).sum::<f32>();
            if d < dist {
                (best, dist) = (i, d);
            }
        }
        self.cache[slot] = key << 8 | best as u32;
        self.shapes[best].code
    }
}

/// Brightness 0..255 to 8 steps, in 16 slightly shifted versions: neighbouring cells use different ones, which softens gradients.
fn curves(pow: f64, gain: f64, cut: f64) -> Vec<u8> {
    (0..16).flat_map(|q| (0..256).map(move |i| ((i as f64 / 255.0).powf(pow) * gain + (q as f64 + 0.5) / 16.0 * 0.96 - cut).floor().clamp(0.0, 7.0) as u8)).collect()
}

struct Cells {
    set: Rc<RefCell<Set>>,
    curves: Vec<u8>,
    boost: f32,
    cols: usize,
    rows: usize,
    px: Bytes,
    chars: Bytes,
    alpha: Bytes,
    rgba: Bytes,
    old: Vec<u32>,
    _keep: [js::Root; 4],
}

impl Cells {
    fn cell(&mut self, x: usize, y: usize) {
        let (px, chars, alpha, rgba) = unsafe { (self.px.slice::<u8>(), self.chars.slice::<u32>(), self.alpha.slice::<f32>(), self.rgba.slice::<u8>()) };
        let (i, stride) = (y * self.cols + x, self.cols * 8);
        let lut = &self.curves[BAYER[(y & 3) * 4 + (x & 3)] << 8..][..256];
        let (mut sum, mut key) = ([0u32; 3], 0u32);
        for n in 0..8 {
            let o = (y * 4 + n / 2) * stride + x * 8 + (n & 1) * 4;
            let p = [px[o] as u32, px[o + 1] as u32, px[o + 2] as u32];
            sum = [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]];
            key |= (lut[level(p)] as u32) << (n * 3);
        }
        if key == 0 {
            chars[i] = 32;
            alpha[i] = 0.0;
            return;
        }
        chars[i] = self.set.borrow_mut().find(key, 1);
        alpha[i] = 1.0;
        let m = *sum.iter().max().unwrap() as f32 / 8.0;
        let f = (255.0 / m).min(if self.boost > 0.0 { self.boost } else { 1.35 + 60.0 / m }) / 8.0;
        for c in 0..3 {
            rgba[i * 4 + c] = (sum[c] as f32 * f + 0.5) as u8;
        }
        rgba[i * 4 + 3] = 255;
    }

    fn draw(&mut self, force: bool) {
        let now: &[u32] = unsafe { self.px.slice() };
        let w = self.cols * 2;
        for y in 0..self.rows {
            for x in 0..self.cols {
                let mut same = !force;
                for q in 0..4 {
                    let o = (y * 4 + q) * w + x * 2;
                    same &= now[o] == self.old[o] && now[o + 1] == self.old[o + 1];
                    self.old[o] = now[o];
                    self.old[o + 1] = now[o + 1];
                }
                if !same {
                    self.cell(x, y);
                }
            }
        }
    }
}

/// `(max * 2 + luminance) / 3`, like in the scripts
fn level(p: [u32; 3]) -> usize {
    ((p[0].max(p[1]).max(p[2]) as f32 * 2.0 + p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11) / 3.0) as usize
}

#[derive(Default)]
struct State {
    sets: Vec<Rc<RefCell<Set>>>,
    list: Vec<Option<Cells>>,
    deep: Option<([f64; 3], Vec<u8>)>,
}

thread_local! {
    static ST: RefCell<State> = RefCell::default();
}

fn set(cw: usize, ch: usize) -> Rc<RefCell<Set>> {
    if let Some(s) = ST.with_borrow(|s| s.sets.iter().find(|q| q.borrow().id == (cw, ch)).cloned()) {
        return s;
    }
    let n = Rc::new(RefCell::new(Set::new(cw, ch)));
    ST.with_borrow_mut(|s| s.sets.push(n.clone()));
    n
}

/// kNew(px, chars, alpha, rgba, cols, rows, cw, ch, gamma, gain, boost)
fn new(a: &Args) -> Result<Val, String> {
    let b = |i| a.bytes(i).ok_or("kNew: array missing");
    let (cols, rows) = (a.u(4) as usize, a.u(5) as usize);
    let c = Cells {
        set: set(a.u(6) as usize, a.u(7) as usize),
        curves: curves(a.f(8), a.f(9), 0.0),
        boost: a.f32(10),
        cols,
        rows,
        px: b(0)?,
        chars: b(1)?,
        alpha: b(2)?,
        rgba: b(3)?,
        old: vec![1; cols * rows * 8],
        _keep: std::array::from_fn(|i| js::Root::new(a.get(i))),
    };
    if c.px.len < cols * rows * 32 || c.chars.len < cols * rows * 4 || c.alpha.len < cols * rows * 4 || c.rgba.len < cols * rows * 4 {
        return Err("kNew: arrays too small".into());
    }
    ST.with_borrow_mut(|s| {
        s.list.push(Some(c));
        // Sizes change rarely: anything older belongs to a layout that is gone
        let n = s.list.len();
        if n > 6 {
            s.list[n - 7] = None;
        }
        Ok(js::number(n as f64 - 1.0))
    })
}
fn with(a: &Args, f: impl FnOnce(&mut Cells)) -> Result<Val, String> {
    ST.with_borrow_mut(|s| {
        if let Some(Some(c)) = s.list.get_mut(a.u(0) as usize) {
            f(c);
        }
    });
    Ok(js::undefined())
}

/// kDeep(px, chars, alpha, rgba, cols, rows, cw, ch, gamma, gain, cut): a whole WebGL picture, bottom line first
fn deep(a: &Args) -> Result<Val, String> {
    let b = |i| a.bytes(i).ok_or("kDeep: array missing");
    let (cols, rows) = (a.u(4) as usize, a.u(5) as usize);
    let (px, chars, alpha, rgba) = unsafe { (b(0)?.slice::<u8>(), b(1)?.slice::<u32>(), b(2)?.slice::<f32>(), b(3)?.slice::<u8>()) };
    let (n, stride, h) = (cols * rows, cols * 8, rows * 4);
    if px.len() < n * 32 || chars.len() < n || alpha.len() < n || rgba.len() < n * 4 {
        return Err("kDeep: arrays too small".into());
    }
    let set = set(a.u(6) as usize, a.u(7) as usize);
    let mut set = set.borrow_mut();
    let par = [a.f(8), a.f(9), a.f(10)];
    let table = ST.with_borrow_mut(|s| match s.deep.take() {
        Some((p, t)) if p == par => t,
        _ => curves(par[0], 7.3 * par[1], par[2]),
    });
    for y in 0..rows {
        let top = (h - 1 - y * 4) * stride;
        for x in 0..cols {
            let i = y * cols + x;
            let lut = &table[BAYER[(y & 3) * 4 + (x & 3)] << 8..][..256];
            let (mut sum, mut key) = ([0u32; 3], 0u32);
            for n in 0..8 {
                let o = top - (n / 2) * stride + x * 8 + (n & 1) * 4;
                let p = [px[o] as u32, px[o + 1] as u32, px[o + 2] as u32];
                sum = [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]];
                key |= (lut[level(p)] as u32) << (n * 3);
            }
            if key == 0 {
                chars[i] = 32;
                alpha[i] = 0.0;
                continue;
            }
            chars[i] = set.find(key, 0);
            alpha[i] = 1.0;
            let m = *sum.iter().max().unwrap() as f32 / 2040.0;
            let f = (0.42 + 0.58 * m.sqrt()) / m.max(0.02) / 8.0;
            for c in 0..3 {
                rgba[i * 4 + c] = (sum[c] as f32 * f + 0.5) as u8;
            }
            rgba[i * 4 + 3] = 255;
        }
    }
    ST.with_borrow_mut(|s| s.deep = Some((par, table)));
    Ok(js::undefined())
}

pub fn install(n: Val) {
    let list: [(&str, js::Native); 5] = [
        ("kNew", new),
        ("kDraw", |a| with(a, |c| c.draw(a.b(1)))),
        ("kCell", |a| {
            with(a, |c| {
                let (x, y) = (a.u(1) as usize, a.u(2) as usize);
                if x < c.cols && y < c.rows {
                    c.cell(x, y);
                }
            })
        }),
        ("kClear", |a| with(a, |c| c.old.fill(1))),
        ("kDeep", deep),
    ];
    for (name, f) in list {
        js::set(n, name, js::function(name, f, 0));
    }
}

pub fn reset() {
    ST.take();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_fit() {
        let mut s = Set::new(8, 17);
        // Only the lower quarter is lit: an underscore. Everything lit: a dense character.
        let low = 7 << 18 | 7 << 21;
        assert_eq!(char::from_u32(s.find(low, 0)), Some('_'));
        let full = char::from_u32(s.find(0xff_ffff, 0)).unwrap();
        assert!("@#MW$B&8%Q".contains(full), "{full}");
        // The second time it comes from the table
        assert_eq!(char::from_u32(s.find(low, 0)), Some('_'));
        assert_eq!(s.find(0, 0), 32);
    }
}
