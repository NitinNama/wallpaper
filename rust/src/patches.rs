//! Small changes to the shared scripts while loading them.
//!
//! The scripts in `wallpapers/_shared` stay exactly as the browser version needs them. Here the parts that draw or search in big
//! loops are handed over to the program. A test makes sure that every piece is still found after the scripts were edited.

pub struct Patch {
    pub file: &'static str,
    pub find: &'static str,
    pub with: &'static str,
}

const fn p(file: &'static str, find: &'static str, with: &'static str) -> Patch {
    Patch { file, find, with }
}

pub const PATCHES: &[Patch] = &[
    // ---- ascii.js: the grid is drawn by src/grid.rs, WebGL is only used for picture effects.
    // Rig wallpapers have their own surface and apply the effects themselves.
    p("ascii.js", r#"const FX = query.has("edit") || fxOn();"#, "const FX = !window.AsciiRig && fxOn();"),
    p("ascii.js", r#"const wantGL = query.get("renderer") !== "canvas" && (!PREVIEW || (FX && !STILL));"#, r#"const wantGL = FX && query.get("renderer") !== "canvas"; let lookNow = "";"#),
    p("ascii.js", "const paintPage = () => { for", "const paintPage = () => { __native.gTheme(bgRGB[0], bgRGB[1], bgRGB[2], themeLut && new Uint8Array([].concat(...themeLut))); for"),
    p("ascii.js", "colorIndex.set(hex, i); }", "colorIndex.set(hex, i); __native.gColor(i, c[0], c[1], c[2], src[0], src[1], src[2]); }"),
    p("ascii.js", "colors[i] = rgbToHex(...colorRGB[i]); }", "colors[i] = rgbToHex(...colorRGB[i]); __native.gColor(i, ...colorRGB[i], ...colorSrc[i]); }"),
    p("ascii.js", "else atlas = makeAtlas(font, s.cw, s.ch, dpr);", "else { __native.gLayout(W, H, s.cols, s.rows, s.cw, s.ch, dpr, font, (PREVIEW ? 2 : 6) * dpr); main._engine = glowCanvas._engine = true; }"),
    p(
        "ascii.js",
        "function render() {\n",
        r#"function render() {
      if (!gl) {
        if (AW._shot && !AW.pet) return; // the rig covers the whole grid
        const want = AW.looks[props.look] ? props.look : "";
        if (want !== lookNow) { lookNow = want; __native.gLook(want, want ? new Uint32Array(AW.looks[want]) : null); }
        __native.gRender(s.chars, s.alpha, RGB ? null : s.fg, RGB ? s.rgba : null, +props.glow || 0);
        return;
      }
"#,
    ),
    p("ascii.js", r#"s.chars[i] = typeof c === "number" ? c : c.codePointAt(0);"#, r#"s.chars[i] = typeof c === "number" ? c : c.length === 1 ? c.charCodeAt(0) : c.codePointAt(0);"#),
    // Tells the main loop how often a picture is wanted, so that nothing wakes up in between
    p("ascii.js", "let raf = 0;\n", "let raf = 0; window.__frameMs = frameMs;\n"),
    // Surfaces do not get lost here, so there is nothing to look after every two seconds
    p("ascii.js", "setInterval(() => {\n      if (recovering) return;", "0 && setInterval(() => {\n      if (recovering) return;"),
    // ---- deep.js: matching characters is done by src/cells.rs
    p("deep.js", "set = shapes(s.cw, s.ch), cache = new Uint8Array(1 << 24)", "set = null, cache = null"),
    p(
        "deep.js",
        "const chars = s.chars, al = s.alpha, rgba = s.rgba, stride = W * 4;",
        "return __native.kDeep(px, s.chars, s.alpha, s.rgba, C, R, s.cw, s.ch, opt.gamma || 0.8, opt.gain || 1, opt.cut || 0); const chars = s.chars, al = s.alpha, rgba = s.rgba, stride = W * 4;",
    ),
    // ---- cells.js: the same
    p(
        "cells.js",
        "opt = opt || {};\n",
        r#"opt = opt || {};
    { const C = s.cols, R = s.rows, W = C * 2, H = R * 4, px = new Uint8ClampedArray(W * H * 4), k = __native.kNew(px, s.chars, s.alpha, s.rgba, C, R, s.cw, s.ch, opt.gamma || 0.6, 7.3 * (opt.gain || 1.06), opt.boost || 0);
      return { W, H, px, drawCell: (x, y) => __native.kCell(k, x, y), draw: (force) => __native.kDraw(k, !!force), clear() { px.fill(0); __native.kClear(k); } }; }
"#,
    ),
    // ---- scene.js: products beyond 32 bits are slow in Windows' own engine; for whole numbers `imul` gives the same bits
    p(
        "scene.js",
        "let h = (x * 374761393 + y * 668265263 + (z | 0) * 1442695041) | 0;",
        r#"if ((x | 0) === x && (y | 0) === y) {
      let q = ((Math.imul(x, 374761393) + Math.imul(y, 668265263)) | 0) + Math.imul(z | 0, 1442695041) | 0;
      q = Math.imul(q ^ (q >>> 13), 1274126177); q ^= q >>> 16;
      return (q < 0 ? q + 4294967296 : q) / 4294967296;
    }
    let h = (x * 374761393 + y * 668265263 + (z | 0) * 1442695041) | 0;"#,
    ),
    // ---- sketch.js: colours above 2^31 make the engine compile the loop over them again and again
    p(
        "sketch.js",
        "{ FI, FT, FZ, FC } = k.pts;",
        "{ FI, FT, FZ } = k.pts, FC = k.pts.signed || (k.pts.signed = new Int32Array(k.pts.FC.buffer, k.pts.FC.byteOffset, k.pts.FC.length));",
    ),
    // ---- rig.js: syntax that Windows' own engine does not know
    p("rig.js", r#".split(/\n|(?<=[;{}]) /)"#, r#".replace(/([;{}]) /g, "$1\n").split("\n")"#),
    p("rig.js", "{ ...base, ", "{ __proto__: base, "),
];

/// Applies all changes for a file. Line ends become `\n`.
pub fn apply(file: &str, src: &str) -> String {
    let mut s = src.replace("\r\n", "\n");
    for p in PATCHES.iter().filter(|p| p.file == file) {
        s = s.replace(p.find, p.with);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_patch_still_fits() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../wallpapers/_shared");
        for p in PATCHES {
            let s = std::fs::read_to_string(dir.join(p.file)).unwrap().replace("\r\n", "\n");
            let n = s.matches(p.find).count();
            // The spread in rig.js appears several times, everything else exactly once
            assert!(n == 1 || (p.find.contains("...base") && n > 1), "{}: {n} x {}", p.file, p.find);
        }
    }
}
