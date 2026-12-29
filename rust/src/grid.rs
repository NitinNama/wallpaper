//! Draws the character grid on the processor, without any graphics driver in memory.
//!
//! The result matches the browser version: glyphs from an atlas, coloured per cell, and on top the "glow", a blurred copy with one
//! pixel per cell that is blended with `screen`. Only cells that changed (and their surroundings, because of the glow) are drawn
//! again. The picture leaves in strips of one text line, so there is never a buffer for the whole screen.

use crate::js::{self, Args, Val};
use crate::text;
use std::arch::x86_64::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// Receives finished strips as BGRX pixels.
pub trait Sink {
    fn strip(&mut self, x: i32, y: i32, w: i32, h: i32, stride: i32, px: &[u32]);
}

#[derive(Default)]
struct Glow {
    /// Nodes per cell. The glow is computed at these points and interpolated in between.
    kx: usize,
    ky: usize,
    /// Reach in cells
    rx: usize,
    ry: usize,
    /// Weight of the cells `-r..=r` around the cell of a node, for every node position inside a cell
    wx: Vec<Vec<f32>>,
    /// The same along y, 16 fractional bits
    wy: Vec<Vec<u16>>,
    /// Per text line: colours blurred along x, `[b, g, r, 0]` per node, 7 fractional bits
    lines: Vec<u16>,
    /// The glow at each node as it was last drawn, 7 fractional bits
    shown: Vec<i16>,
    /// Colours of one text line, with empty cells at both ends
    src: Vec<[f32; 4]>,
    /// Interpolation along x inside a cell: pixels that lie between the same two nodes
    at: Vec<Between>,
}

struct Between {
    node: usize,
    /// First pixel
    from: usize,
    /// Way from the node to the next one for two pixels each, for all four channels, 15 fractional bits
    way: Vec<[i16; 8]>,
}

#[derive(Default)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    cols: usize,
    rows: usize,
    cw: usize,
    ch: usize,
    dpr: f32,
    font: String,
    bg: [u8; 3],
    /// Bytes per glyph line in `masks`: coverage repeated for all four channels, rounded up to 16
    pitch: usize,
    slots: HashMap<u32, u16>,
    masks: Vec<u8>,
    colors: Vec<[u8; 3]>,
    /// Colours before the theme, they decide which character a "look" picks
    sources: Vec<[u8; 3]>,
    theme: Option<Vec<u8>>,
    look: Option<Look>,
    /// Glyph (16 bits), alpha (8), colour (24) of each cell: now and as last drawn
    cells: Vec<u64>,
    old: Vec<u64>,
    glow: Glow,
    strength: f32,
    all: bool,
    strip: Vec<u32>,
    ink: HashMap<u32, f32>,
}

struct Look {
    name: String,
    set: Vec<u32>,
}

const EMPTY: u64 = 0;

fn pack(slot: u16, a: u8, c: [u8; 3]) -> u64 {
    (slot as u64) << 32 | (a as u64) << 24 | (c[0] as u64) << 16 | (c[1] as u64) << 8 | c[2] as u64
}

/// Same mix of luminance and maximum as in ascii.js
fn luminance(r: u8, g: u8, b: u8) -> usize {
    (0.5 * (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64) + 0.5 * r.max(g).max(b) as f64) as usize
}

/// Coverage of a character in a w x h field, drawn like `drawGlyph` in ascii.js.
fn glyph(code: u32, font: &str, w: usize, h: usize, dpr: f32) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    if (0xe100..=0xe25f).contains(&code) {
        return pattern(code, w, h).unwrap_or(out);
    }
    let Some(c) = char::from_u32(code) else { return out };
    for m in text::draw(font, c.encode_utf8(&mut [0; 4]), w as f32 / 2.0, h as f32 / 2.0 + dpr * 0.5, "center", "middle", [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 255) {
        for y in 0..m.h {
            for x in 0..m.w {
                let (px, py) = (m.x + x as i32, m.y + y as i32);
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    let o = &mut out[py as usize * w + px as usize];
                    *o = (*o).max(m.a[y * m.w + x]);
                }
            }
        }
    }
    out
}

/// The engine's own characters in the private Unicode area: Braille dots and patterns with 16 strengths.
fn pattern(code: u32, w: usize, h: usize) -> Option<Vec<u8>> {
    use tiny_skia::*;
    let mut pm = Pixmap::new(w as u32, h as u32)?;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(Color::WHITE);
    let (wf, hf) = (w as f32, h as f32);
    let t = Transform::identity();
    let mut oval = |cx: f32, cy: f32, rx: f32, ry: f32| {
        if let Some(p) = Rect::from_ltrb(cx - rx, cy - ry, cx + rx, cy + ry).and_then(PathBuilder::from_oval) {
            pm.fill_path(&p, &paint, FillRule::Winding, t, None);
        }
    };
    if code < 0xe200 {
        let r = ((wf / 4.0).min(hf / 8.0) * 0.8).max(0.55);
        for n in 0..8 {
            if (code - 0xe100) >> n & 1 == 1 {
                oval(wf * (0.25 + (n & 1) as f32 * 0.5), hf * (0.125 + (n >> 1) as f32 * 0.25), r, r);
            }
        }
    } else {
        let (kind, v, cx, cy) = ((code - 0xe200) >> 4, ((code & 15) + 1) as f32 / 16.0, wf / 2.0, hf / 2.0);
        let a = v.sqrt();
        let mut b = PathBuilder::new();
        let mut line = 0.0;
        match kind {
            0 => oval(cx, cy, wf * 0.56 * a, hf * 0.5 * a),
            1 => {
                let (p, q) = (wf * 0.66 * a, hf * 0.6 * a);
                b.move_to(cx, cy - q);
                b.line_to(cx + p, cy);
                b.line_to(cx, cy + q);
                b.line_to(cx - p, cy);
                b.close();
            }
            5 => {
                let m = (wf * 0.06).max(0.5);
                b.push_rect(Rect::from_ltrb(m, m, wf - m, hf - m)?);
            }
            2 => {
                let (p, q) = (wf * (0.2 + 0.32 * a), hf * (0.14 + 0.24 * a));
                line = (wf * (0.06 + 0.3 * v)).max(0.6);
                b.move_to(cx - p, cy - q);
                b.line_to(cx + p, cy + q);
                b.move_to(cx + p, cy - q);
                b.line_to(cx - p, cy + q);
            }
            3 => {
                line = (wf * (0.06 + 0.75 * v)).max(0.5);
                for d in [-wf, 0.0, wf] {
                    b.move_to(cx - wf + d, cy + hf);
                    b.line_to(cx + wf + d, cy - hf);
                }
            }
            _ => {
                line = (wf * (0.05 + 0.85 * v)).max(0.5);
                b.move_to(cx, 0.0);
                b.line_to(cx, hf);
            }
        }
        if let Some(p) = b.finish() {
            if line > 0.0 {
                pm.stroke_path(&p, &paint, &Stroke { width: line, ..Default::default() }, t, None);
            } else {
                pm.fill_path(&p, &paint, FillRule::Winding, t, None);
            }
        }
    }
    Some(pm.data().chunks_exact(4).map(|p| p[3]).collect())
}

/// Weights of neighbouring cells for a point inside a cell: the browser stretches the small picture smoothly (a tent as wide as a
/// cell) and then blurs it (a bell curve). Both together are one convolution.
fn weights(cell: f32, sigma: f32, nodes: usize) -> (usize, Vec<Vec<f32>>) {
    let r = (1.0 + 2.6 * sigma / cell).ceil() as usize;
    let table = (0..nodes)
        .map(|n| {
            let x = n as f32 * cell / nodes as f32;
            let mut w: Vec<f32> = (0..=2 * r)
                .map(|i| {
                    let d = x - (i as f32 - r as f32 + 0.5) * cell;
                    // Sum of the tent at 41 points under the bell curve
                    (-20..=20)
                        .map(|k| {
                            let t = k as f32 / 20.0 * 3.0;
                            (-t * t / 2.0).exp() * (1.0 - ((d - t * sigma) / cell).abs()).max(0.0)
                        })
                        .sum()
                })
                .collect();
            let sum: f32 = w.iter().sum();
            w.iter_mut().for_each(|v| *v /= sum);
            w
        })
        .collect();
    (r, table)
}

impl Grid {
    fn layout(&mut self, w: usize, h: usize, cols: usize, rows: usize, cw: usize, ch: usize, dpr: f32, font: String, blur: f32) {
        let n = cols * rows;
        (self.w, self.h, self.cols, self.rows, self.cw, self.ch, self.dpr, self.font) = (w, h, cols, rows, cw, ch, dpr, font);
        self.pitch = (cw * 4).div_ceil(16) * 16;
        self.slots.clear();
        // Glyph 0 is empty
        self.masks = vec![0; self.pitch * ch];
        self.cells = vec![EMPTY; n];
        self.old = vec![EMPTY; n];
        let nodes = |c: usize| (c as f32 / (blur * 0.75)).ceil().max(1.0) as usize;
        let (kx, ky) = (nodes(cw), nodes(ch));
        let ((rx, wx), (ry, wy)) = (weights(cw as f32, blur, kx), weights(ch as f32, blur, ky));
        let place = |p: usize| (p as f32 + 0.5) * kx as f32 / cw as f32;
        let at = (0..kx)
            .filter_map(|node| {
                let own: Vec<i16> = (0..cw).filter(|p| place(*p) as usize == node).map(|p| (place(p).fract() * 32767.0) as i16).collect();
                let from = (0..cw).find(|p| place(*p) as usize == node)?;
                let way = own.chunks(2).map(|t| std::array::from_fn(|i| t[(i / 4).min(t.len() - 1)])).collect();
                Some(Between { node, from, way })
            })
            .collect();
        let wy = wy.into_iter().map(|w| w.into_iter().map(|w| (w * 65536.0).min(65535.0) as u16).collect()).collect();
        self.glow = Glow { kx, ky, rx, ry, wx, wy, lines: Vec::new(), src: Vec::new(), shown: Vec::new(), at };
        self.strip = Vec::new();
        self.all = true;
    }

    fn slot(&mut self, code: u32) -> u16 {
        if let Some(s) = self.slots.get(&code) {
            return *s;
        }
        if self.slots.len() >= 60_000 {
            self.slots.clear();
            self.masks.truncate(self.pitch * self.ch);
            self.all = true;
        }
        let g = glyph(code, &self.font, self.cw, self.ch, self.dpr);
        let s = self.slots.len() as u16 + 1;
        for line in g.chunks_exact(self.cw) {
            let start = self.masks.len();
            self.masks.extend(line.iter().flat_map(|m| [*m; 4]));
            self.masks.resize(start + self.pitch, 0);
        }
        self.slots.insert(code, s);
        s
    }

    /// Share of its cell a character covers, measured like in ascii.js
    fn ink(&mut self, code: u32) -> f32 {
        if let Some(v) = self.ink.get(&code) {
            return *v;
        }
        let stack = self.font.split_once("px ").map_or("Consolas", |f| f.1);
        let g = glyph(code, &format!("32px {stack}"), 24, 40, 1.0);
        let v = (g.iter().map(|a| *a as f32).sum::<f32>() / (24.0 * 40.0 * 255.0) / 0.36).min(1.0);
        self.ink.insert(code, v);
        v
    }

    /// Takes over the state of the page. `fg` holds colour numbers, `rgba` direct colours.
    fn update(&mut self, chars: &[u32], alpha: &[f32], fg: Option<&[u16]>, rgba: Option<&[u8]>, glow: f32) {
        let n = self.cells.len().min(chars.len()).min(alpha.len());
        if self.strength != glow {
            self.strength = glow;
            self.all = true;
        }
        let (mut last, mut slot) = (0, 0);
        let look = self.look.take();
        for i in 0..n {
            let (mut c, mut a) = (chars[i], alpha[i]);
            if c == 32 || a <= 0.02 || a.is_nan() {
                self.cells[i] = EMPTY;
                continue;
            }
            let k = fg.map_or(0, |f| f[i] as usize);
            if let Some(l) = &look {
                let s = rgba.map_or_else(|| self.sources.get(k).copied().unwrap_or_default(), |q| [q[i * 4], q[i * 4 + 1], q[i * 4 + 2]]);
                let v = (self.ink(c) * a * (0.25 + 0.75 * s[0].max(s[1]).max(s[2]) as f32 / 255.0)).sqrt();
                if l.name == "raster" {
                    if v < (BAYER[(i / self.cols & 3) * 4 + (i % self.cols & 3)] as f32 + 0.5) / 16.0 {
                        self.cells[i] = EMPTY;
                        continue;
                    }
                    (c, a) = (l.set[0], a.max(0.75));
                } else {
                    c = l.set[((v * l.set.len() as f32) as usize).min(l.set.len() - 1)];
                    a = if l.name == "mosaik" { v.max(0.08) } else { a.max(0.6) };
                }
            }
            let mut rgb = match rgba {
                Some(q) => [q[i * 4], q[i * 4 + 1], q[i * 4 + 2]],
                None => self.colors.get(k).copied().unwrap_or([255; 3]),
            };
            if let (Some(t), true) = (&self.theme, rgba.is_some()) {
                let l = luminance(rgb[0], rgb[1], rgb[2]) * 3;
                rgb = [t[l], t[l + 1], t[l + 2]];
            }
            if c != last {
                (last, slot) = (c, self.slot(c));
            }
            self.cells[i] = pack(slot, if a >= 1.0 { 255 } else { (a * 255.0) as u8 }, rgb);
        }
        self.look = look;
    }

    /// Draws everything that changed since the last call.
    pub fn draw(&mut self, sink: &mut dyn Sink) {
        if self.cells.is_empty() {
            return;
        }
        let (cols, rows) = (self.cols, self.rows);
        let all = std::mem::take(&mut self.all);
        let glow = self.strength > 0.01;
        // Which cells changed
        let changed: Vec<u8> = if all { vec![1; cols * rows] } else { self.cells.iter().zip(&self.old).map(|(a, b)| (a != b) as u8).collect() };
        let mut runs = Vec::new();
        let mut dirty = changed;
        if glow {
            dirty = self.spread(dirty, all);
        }
        let mut lines = Halo::default();
        let mut strip = std::mem::take(&mut self.strip);
        // Several text lines are shown at once. More than this would not fit into the cache of the processor.
        let group = (64 / self.ch).max(1);
        let mut any = vec![0u8; cols];
        for y0 in (0..rows).step_by(group) {
            let y1 = (y0 + group).min(rows);
            any.fill(0);
            for line in dirty[y0 * cols..y1 * cols].chunks_exact(cols) {
                any.iter_mut().zip(line).for_each(|(a, d)| *a |= d);
            }
            // Showing a piece takes as long as drawing about 100 cells
            find_runs(&any, 0, 100, &mut runs);
            let h = (y1 * self.ch).min(self.h).saturating_sub(y0 * self.ch);
            if h == 0 {
                break;
            }
            for &(x0, x1) in &runs {
                let stride = (x1 - x0) * self.cw;
                // Room for the last vector of a line
                strip.resize(stride * self.ch * group + 8, 0);
                for y in y0..y1 {
                    let part = (y - y0) * self.ch;
                    self.line(y, x0, x1, self.ch.min(h.saturating_sub(part)), glow, &mut lines, &mut strip[part * stride..]);
                }
                let w = stride.min(self.w.saturating_sub(x0 * self.cw));
                sink.strip((x0 * self.cw) as i32, (y0 * self.ch) as i32, w as i32, h as i32, stride as i32, &strip);
            }
        }
        self.strip = strip;
        self.old.copy_from_slice(&self.cells);
    }

    /// Blurs the colours of a line along x, for the cells in `runs`, which already contain everything a change can reach.
    fn blur_line(&mut self, y: usize, runs: &[(usize, usize)]) {
        if runs.is_empty() && !self.glow.lines.is_empty() {
            return;
        }
        let (cols, g) = (self.cols, &mut self.glow);
        let nodes = cols * g.kx + 1;
        if g.lines.is_empty() {
            g.lines = vec![0; nodes * 4 * self.rows];
        }
        let mut src = std::mem::take(&mut g.src);
        src.resize(cols + 2 * g.rx + 1, [0f32; 4]);
        for &(x0, x1) in runs {
            for x in x0.saturating_sub(g.rx)..(x1 + g.rx + 1).min(cols) {
                let c = self.cells[y * cols + x];
                let k = (c >> 24 & 255) as f32 / 255.0 * 0.6 * 128.0;
                src[g.rx + x] = [(c & 255) as f32 * k, (c >> 8 & 255) as f32 * k, (c >> 16 & 255) as f32 * k, 0.0];
            }
            let out = &mut g.lines[y * nodes * 4..][..nodes * 4];
            for n in x0 * g.kx..=(x1 * g.kx).min(nodes - 1) {
                let w = &g.wx[n % g.kx];
                let s = &src[n / g.kx..][..w.len()];
                unsafe {
                    let mut sum = _mm_setzero_ps();
                    for (c, w) in s.iter().zip(w) {
                        sum = _mm_add_ps(sum, _mm_mul_ps(_mm_loadu_ps(c.as_ptr()), _mm_set1_ps(*w)));
                    }
                    _mm_storel_epi64(out[n * 4..][..4].as_mut_ptr() as _, _mm_packs_epi32(_mm_cvtps_epi32(sum), _mm_setzero_si128()));
                }
            }
        }
        g.src = src;
    }

    /// Computes the glow again around the changed cells. Returns all cells that look different because of it: a small spark reaches
    /// many cells, but in most of them its light is weaker than one step of brightness.
    fn spread(&mut self, changed: Vec<u8>, all: bool) -> Vec<u8> {
        let (cols, rows, rx, ry) = (self.cols, self.rows, self.glow.rx, self.glow.ry);
        let mut runs = Vec::new();
        for y in 0..rows {
            find_runs(&changed[y * cols..][..cols], rx, 1, &mut runs);
            self.blur_line(y, &runs);
        }
        let mut dirty = changed.clone();
        let (kx, ky, nodes) = (self.glow.kx, self.glow.ky, cols * self.glow.kx + 1);
        // The node one step before the end is read together with the last one
        self.glow.shown.resize((nodes + 1) * 4 * (rows * ky + 1), 0);
        let mut near = vec![0u8; cols];
        let (mut new, mut sum) = (Vec::new(), Vec::new());
        for row in 0..=rows * ky {
            near.fill(0);
            for y in (row / ky).saturating_sub(ry)..(row / ky + ry + 1).min(rows) {
                near.iter_mut().zip(&changed[y * cols..]).for_each(|(n, c)| *n |= c);
            }
            find_runs(&near, rx, 1, &mut runs);
            for &(x0, x1) in &runs {
                self.node_line(row, x0 * kx, x1 * kx + 1, &mut new, &mut sum);
                let old = &mut self.glow.shown[(row * (nodes + 1) + x0 * kx) * 4..][..new.len()];
                for (i, (o, n)) in old.chunks_exact_mut(4).zip(new.chunks_exact(4)).enumerate() {
                    const STEP: i16 = 100;
                    unsafe {
                        let (a, b) = (_mm_loadl_epi64(o.as_ptr() as _), _mm_loadl_epi64(n.as_ptr() as _));
                        let far = _mm_cmpgt_epi16(_mm_max_epi16(_mm_sub_epi16(a, b), _mm_sub_epi16(b, a)), _mm_set1_epi16(STEP - 1));
                        if !all && _mm_movemask_epi8(far) == 0 {
                            continue;
                        }
                    }
                    o.copy_from_slice(n);
                    // The cells that touch this node
                    let n = x0 * kx + i;
                    for y in (row.max(1) - 1) / ky..=(row / ky).min(rows - 1) {
                        dirty[y * cols..][(n.max(1) - 1) / kx..=(n / kx).min(cols - 1)].fill(1);
                    }
                }
            }
        }
        dirty
    }

    /// Glow at the nodes `n0..n1` of one line, ready to blend: brightened, limited and multiplied by its strength, 7 fractional bits.
    fn node_line(&self, row: usize, n0: usize, n1: usize, out: &mut Vec<i16>, sum: &mut Vec<u16>) {
        let g = &self.glow;
        let nodes = self.cols * g.kx + 1;
        let (line, sub) = (row / g.ky, row % g.ky);
        let len = (n1 - n0) * 4;
        out.resize(len, 0);
        sum.clear();
        sum.resize(len, 0);
        for (i, w) in g.wy[sub].iter().enumerate() {
            let y = line as isize + i as isize - g.ry as isize;
            if y >= 0 && (y as usize) < self.rows {
                add_weighted(sum, &g.lines[(y as usize * nodes + n0) * 4..][..len], *w);
            }
        }
        finish(out, sum, (self.strength.min(1.0) * 65535.0) as u16);
    }

    /// One line of nodes, stretched to the pixels of the cells `x0..x1`.
    fn glow_line(&self, row: usize, x0: usize, x1: usize, out: &mut Vec<i16>, lit: &mut Vec<bool>) {
        let (kx, cw) = (self.glow.kx, self.cw);
        let nodes = &self.glow.shown[(row * (self.cols * kx + 2) + x0 * kx) * 4..][..((x1 - x0) * kx + 2) * 4];
        // Room for the second of two pixels at the end
        out.resize((x1 - x0) * cw * 4 + 4, 0);
        lit.clear();
        let mut cells = out.as_mut_ptr();
        for n in (0..x1 - x0).map(|i| &nodes[i * kx * 4..][..kx * 4 + 4]) {
            // Safety: every pair of pixels starts inside its cell, and there is room for one more pixel after the last cell
            unsafe {
                let most = n.chunks_exact(4).fold(_mm_setzero_si128(), |m, v| _mm_max_epi16(m, _mm_loadl_epi64(v.as_ptr() as _)));
                // Less than half a step of brightness is nothing
                let on = _mm_movemask_epi8(_mm_cmpgt_epi16(most, _mm_set1_epi16(63))) != 0;
                lit.push(on);
                if on {
                    for b in &self.glow.at {
                        let two = _mm_loadu_si128(n[b.node * 4..][..8].as_ptr() as _);
                        let one = _mm_unpacklo_epi64(two, two);
                        let d = _mm_sub_epi16(_mm_unpackhi_epi64(two, two), one);
                        let mut o = cells.add(b.from * 4) as *mut __m128i;
                        for way in &b.way {
                            let d = _mm_mulhi_epi16(d, _mm_loadu_si128(way.as_ptr() as _));
                            _mm_storeu_si128(o, _mm_add_epi16(one, _mm_add_epi16(d, d)));
                            o = o.add(1);
                        }
                    }
                } else {
                    std::ptr::write_bytes(cells, 0, cw * 4);
                }
                cells = cells.add(cw * 4);
            }
        }
    }

    /// Draws the cells `x0..x1` of one text line into the strip.
    #[allow(clippy::too_many_arguments)]
    fn line(&self, y: usize, x0: usize, x1: usize, h: usize, glow: bool, halo: &mut Halo, strip: &mut [u32]) {
        let (cw, ch, g) = (self.cw, self.ch, &self.glow);
        let stride = (x1 - x0) * cw;
        let bg = u32::from_be_bytes([0, self.bg[0], self.bg[1], self.bg[2]]);
        let cells = &self.cells[y * self.cols + x0..][..x1 - x0];
        if halo.range != (x0, x1) {
            halo.range = (x0, x1);
            halo.have = usize::MAX - 1;
        }
        for py in 0..h {
            let row = &mut strip[py * stride..][..stride + 8];
            if bg == 0 {
                row[..stride].fill(0);
            } else {
                row[..stride].fill(bg);
            }
            unsafe {
                let zero = _mm_setzero_si128();
                for (i, c) in cells.iter().enumerate() {
                    if *c == EMPTY {
                        continue;
                    }
                    let a = *c >> 24 & 255;
                    // Colour and background, both already weighted with the alpha of the cell
                    let part = |v: u64| (v & 255) * a / 255;
                    let col = part(*c) | part(*c >> 8) << 16 | part(*c >> 16) << 32;
                    let col = _mm_set1_epi64x(col as i64);
                    let m = self.masks.as_ptr().add(((c >> 32) as usize * ch + py) * self.pitch) as *const __m128i;
                    let o = row.as_mut_ptr().add(i * cw) as *mut __m128i;
                    let back = (bg != 0).then(|| {
                        let q = bg as u64;
                        _mm_set1_epi64x((part(q) | part(q >> 8) << 16 | part(q >> 16) << 32) as i64)
                    });
                    for k in 0..cw.div_ceil(4) {
                        let v = _mm_loadu_si128(m.add(k));
                        let wide = |q: __m128i| _mm_add_epi16(q, _mm_srli_epi16(q, 7));
                        let (lo, hi) = (wide(_mm_unpacklo_epi8(v, zero)), wide(_mm_unpackhi_epi8(v, zero)));
                        let mul = |c: __m128i, q: __m128i| _mm_srli_epi16(_mm_mullo_epi16(c, q), 8);
                        let mut r = _mm_packus_epi16(mul(col, lo), mul(col, hi));
                        if let Some(b) = back {
                            let keep = _mm_subs_epu8(_mm_set1_epi32(bg as i32), _mm_packus_epi16(mul(b, lo), mul(b, hi)));
                            r = _mm_adds_epu8(r, keep);
                        }
                        _mm_storeu_si128(o.add(k), r);
                    }
                    if i + 1 < cells.len() && !cw.is_multiple_of(4) {
                        // The last vector reached into the next cell
                        row[(i + 1) * cw..][..4].fill(bg);
                    }
                }
            }
            if !glow {
                continue;
            }
            let f = (py as f32 + 0.5) * g.ky as f32 / ch as f32;
            halo.load(self, y * g.ky + f as usize, x0, x1);
            for (x, len) in &halo.lit {
                let (from, to) = (x * cw * 4, (x + len) * cw * 4);
                let px = unsafe { std::slice::from_raw_parts_mut(row.as_mut_ptr() as *mut u8, stride * 4) };
                screen(&mut px[from..to], &halo.a[from..to], &halo.d[from..to], (f.fract() * 32767.0) as i16);
            }
        }
    }
}

/// Runs of marked cells, each made wider by `reach` on both sides. Those with at most `gap` cells between them become one.
fn find_runs(marked: &[u8], reach: usize, gap: usize, runs: &mut Vec<(usize, usize)>) {
    runs.clear();
    let mut x = 0;
    while let Some(i) = marked[x..].iter().position(|m| *m != 0) {
        let start = x + i;
        let end = marked[start..].iter().position(|m| *m == 0).map_or(marked.len(), |n| start + n);
        let (a, b) = (start.saturating_sub(reach), (end + reach).min(marked.len()));
        match runs.last_mut() {
            Some(r) if a <= r.1 + gap => r.1 = b,
            _ => runs.push((a, b)),
        }
        x = end;
    }
}

const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// The glow between two lines of nodes, already stretched to pixels: `a` is the upper line, `d` twice the way to the lower one.
#[derive(Default)]
struct Halo {
    a: Vec<i16>,
    b: Vec<i16>,
    d: Vec<i16>,
    have: usize,
    /// Cells for which the lines are, in the next text line they often are the same
    range: (usize, usize),
    /// Which cells have any light in `a` and `b`
    cells: [Vec<bool>; 2],
    /// Runs of lit cells
    lit: Vec<(usize, usize)>,
}

impl Halo {
    fn load(&mut self, g: &Grid, n: usize, x0: usize, x1: usize) {
        if self.have == n {
            return;
        }
        if self.have.wrapping_add(1) == n {
            std::mem::swap(&mut self.a, &mut self.b);
            self.cells.swap(0, 1);
        } else {
            let (line, cells) = (&mut self.a, &mut self.cells[0]);
            g.glow_line(n, x0, x1, line, cells);
        }
        let (line, cells) = (&mut self.b, &mut self.cells[1]);
        g.glow_line(n + 1, x0, x1, line, cells);
        self.have = n;
        self.d.resize(self.a.len(), 0);
        for ((d, a), b) in self.d.iter_mut().zip(&self.a).zip(&self.b) {
            *d = b.wrapping_sub(*a).wrapping_mul(2);
        }
        self.lit.clear();
        for (x, (a, b)) in self.cells[0].iter().zip(&self.cells[1]).enumerate() {
            match self.lit.last_mut() {
                _ if !(a | b) => {}
                Some((s, n)) if *s + *n == x => *n += 1,
                _ => self.lit.push((x, 1)),
            }
        }
    }
}

/// Functions that are built twice: newer processors work on twice as many numbers at once.
macro_rules! fast {
    ($($(#[$doc:meta])* fn $name:ident($($arg:ident: $t:ty),*) $body:block)*) => { $(
        $(#[$doc])*
        fn $name($($arg: $t),*) {
            #[target_feature(enable = "avx2")]
            fn wide($($arg: $t),*) $body
            fn plain($($arg: $t),*) $body
            if std::is_x86_feature_detected!("avx2") { unsafe { wide($($arg),*) } } else { plain($($arg),*) }
        }
    )* };
}
fast! {
    fn add_weighted(sum: &mut [u16], src: &[u16], w: u16) {
        for (o, s) in sum.iter_mut().zip(src) {
            *o = o.wrapping_add(((*s as u32 * w as u32) >> 16) as u16);
        }
    }
    fn finish(out: &mut [i16], sum: &[u16], k: u16) {
        for (o, s) in out.iter_mut().zip(sum) {
            let v = s.wrapping_add(*s >> 1).min(255 * 128);
            *o = ((v as u32 * k as u32) >> 16) as i16;
        }
    }
    /// `px = 1 - (1 - px) * (1 - glow)` for the glow `a + d * t / 65536`
    fn screen(px: &mut [u8], a: &[i16], d: &[i16], t: i16) {
        for ((p, a), d) in px.iter_mut().zip(a).zip(d) {
            // Rounding may go a little below zero
            let s = (a.wrapping_add(((*d as i32 * t as i32) >> 16) as i16).max(0) >> 7) as u16;
            let b = *p as u16;
            *p = (b + s).wrapping_sub(b.wrapping_mul(s).wrapping_add(255) >> 8) as u8;
        }
    }
}

thread_local! {
    static GRID: RefCell<Grid> = RefCell::default();
}

pub fn with<R>(f: impl FnOnce(&mut Grid) -> R) -> R {
    GRID.with_borrow_mut(f)
}
pub fn reset() {
    GRID.take();
}
/// Everything has to be drawn again, e.g. because the window was covered or moved.
pub fn invalidate() {
    with(|g| g.all = true);
}

fn rgb(a: &Args, i: usize) -> [u8; 3] {
    [a.f(i).round() as u8, a.f(i + 1).round() as u8, a.f(i + 2).round() as u8]
}

pub fn install(n: Val) {
    let list: [(&str, js::Native); 6] = [
        // gLayout(w, h, cols, rows, cw, ch, dpr, font, blur in pixels)
        ("gLayout", |a| {
            let u = |i| a.u(i) as usize;
            with(|g| g.layout(u(0), u(1), u(2), u(3), u(4), u(5), a.f32(6), a.s(7), a.f32(8)));
            Ok(js::undefined())
        }),
        // gColor(number, themed r, g, b, original r, g, b)
        ("gColor", |a| {
            with(|g| {
                let i = a.u(0) as usize;
                if g.colors.len() <= i {
                    g.colors.resize(i + 1, [0; 3]);
                    g.sources.resize(i + 1, [0; 3]);
                }
                g.colors[i] = rgb(a, 1);
                g.sources[i] = rgb(a, 4);
            });
            Ok(js::undefined())
        }),
        // gTheme(background r, g, b, table of 256 colours or null)
        ("gTheme", |a| {
            let t = a.bytes(3).map(|b| unsafe { b.slice::<u8>().to_vec() }).filter(|t| t.len() >= 768);
            with(|g| {
                g.bg = rgb(a, 0);
                g.theme = t;
                g.all = true;
            });
            Ok(js::undefined())
        }),
        // gLook(name, characters): "" switches back
        ("gLook", |a| {
            let (name, set) = (a.s(0), a.bytes(1).map(|b| unsafe { b.slice::<u32>().to_vec() }).unwrap_or_default());
            with(|g| {
                if set.is_empty() {
                    g.look = None;
                } else if g.look.as_ref().is_none_or(|l| l.name != name) {
                    let mut set = set;
                    if set[0] < 0xe100 {
                        let mut k: Vec<(f32, u32)> = set.iter().map(|c| (g.ink(*c), *c)).collect();
                        k.sort_by(|a, b| a.0.total_cmp(&b.0));
                        set = k.into_iter().map(|c| c.1).collect();
                    }
                    g.look = Some(Look { name, set });
                }
            });
            Ok(js::undefined())
        }),
        // gRender(chars, alpha, fg or null, rgba or null, glow)
        ("gRender", |a| {
            let (Some(c), Some(al)) = (a.bytes(0), a.bytes(1)) else { return Err("gRender: arrays missing".into()) };
            unsafe {
                let fg = a.bytes(2).map(|b| &*b.slice::<u16>());
                let rgba = a.bytes(3).map(|b| &*b.slice::<u8>());
                with(|g| g.update(c.slice(), al.slice(), fg, rgba, a.f32(4)));
            }
            crate::page::paint();
            Ok(js::undefined())
        }),
        ("gInk", |a| Ok(js::number(with(|g| g.ink(a.u(0))) as f64))),
    ];
    for (name, f) in list {
        js::set(n, name, js::function(name, f, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub struct Picture(pub usize, pub Vec<u32>);
    impl Sink for Picture {
        fn strip(&mut self, x: i32, y: i32, w: i32, h: i32, stride: i32, px: &[u32]) {
            for j in 0..h as usize {
                let to = (y as usize + j) * self.0 + x as usize;
                self.1[to..to + w as usize].copy_from_slice(&px[j * stride as usize..][..w as usize]);
            }
        }
    }

    fn grid(cw: usize, ch: usize) -> Grid {
        let mut g = Grid::default();
        g.layout(cw * 20 - 3, ch * 8 - 5, 20, 8, cw, ch, 1.0, "14px Consolas".into(), 6.0);
        g.colors = vec![[255, 0, 0], [0, 255, 0]];
        g
    }

    #[test]
    fn weights_add_up() {
        let (r, w) = weights(8.0, 6.0, 2);
        assert!(r >= 2);
        for q in &w {
            assert!((q.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
        // Point 0 is the left edge of a cell: equally far from the cell itself and the one before
        assert!((w[0][r] - w[0][r - 1]).abs() < 1e-3);
    }

    #[test]
    fn redraws_only_what_changed() {
        for (cw, ch) in [(8, 17), (9, 18), (5, 11), (13, 26)] {
            for glow in [0.0, 0.5] {
                let mut g = grid(cw, ch);
                let (mut c, mut a, mut f) = (vec![32u32; 160], vec![0f32; 160], vec![0u16; 160]);
                let mut p = Picture(g.w, vec![1; g.w * g.h]);
                c[45] = 77;
                a[45] = 1.0;
                g.update(&c, &a, Some(&f), None, glow);
                g.draw(&mut p);
                (c[120], a[120], f[120]) = (64, 0.5, 1);
                (c[45], a[45]) = (32, 0.0);
                g.update(&c, &a, Some(&f), None, glow);
                g.draw(&mut p);
                // The partly updated picture has to equal one drawn at once
                let mut q = Picture(g.w, vec![2; g.w * g.h]);
                let mut n = grid(cw, ch);
                n.update(&c, &a, Some(&f), None, glow);
                n.draw(&mut q);
                // Light that changed by less than one step may stay as it was
                let near = |a: u32, b: u32| (0..3).all(|c| (a >> (c * 8) & 255).abs_diff(b >> (c * 8) & 255) <= 1);
                let off = p.1.iter().zip(&q.1).filter(|(a, b)| if glow > 0.0 { !near(**a, **b) } else { a != b }).count();
                assert_eq!(off, 0, "{cw}x{ch}, glow {glow}");
                assert!(q.1.iter().any(|v| v >> 8 & 255 > 60), "green is visible");
                assert!(q.1.iter().all(|v| v >> 16 & 255 == 0), "no red left");
            }
        }
    }

    #[test]
    fn glow_is_the_blurred_colour() {
        // A field of equal cells: far from the edge the glow must reach colour * 0.6 * 1.5 * strength
        let mut g = grid(8, 16);
        g.colors[0] = [100, 100, 100];
        g.update(&[0x20ac; 160], &[1.0; 160], Some(&[0; 160]), None, 0.5);
        let mut n = Vec::new();
        (0..8).for_each(|y| g.blur_line(y, &[(0, 20)]));
        g.node_line(4 * g.glow.ky, 0, 21, &mut n, &mut Vec::new());
        let v = n[10 * 4] as f32 / 128.0;
        assert!((v - 45.0).abs() < 1.0, "{v}");
    }

    #[test]
    fn faint_glow_stays_faint() {
        let mut g = grid(9, 18);
        g.colors[0] = [3, 255, 6];
        for alpha in [0.03, 0.1, 0.4, 1.0] {
            let (mut c, mut a) = (vec![32u32; 160], vec![0f32; 160]);
            (c[70], a[70]) = (0xa6, alpha);
            let mut p = Picture(g.w, vec![0; g.w * g.h]);
            g.update(&c, &a, Some(&[0; 160]), None, 0.55);
            g.draw(&mut p);
            assert!(p.1.iter().all(|v| v >> 16 & 255 < 8 && v & 255 < 12), "only green, alpha {alpha}");
        }
    }

    #[test]
    fn a_coloured_background_shines_through() {
        let mut g = grid(8, 16);
        g.bg = [10, 20, 30];
        let mut p = Picture(g.w, vec![0; g.w * g.h]);
        g.update(&[0xe25f; 160], &[1.0; 160], Some(&[0; 160]), None, 0.0);
        g.draw(&mut p);
        // Pattern E25F is a full tile with a thin gap: red inside, background at the rim
        let at = |x: usize, y: usize| p.1[y * (8 * 20 - 3) + x];
        assert_eq!(at(4, 8), 0xff0000);
        assert_ne!(at(0, 0), 0xff0000);
        assert!(at(0, 0) & 255 > 10);
    }
}
