/* AsciiLive – Handy und PC verbinden, ohne Server und ohne Konto.
 *
 * Favoriten und Einstellungen werden zusammengepackt und stecken komplett im Link hinter dem # (dieser Teil wird nie an einen Server
 * geschickt). Derselbe Link steht im QR-Code. Beide Galerien (Windows und Android) benutzen diese Datei.
 *   pack(daten, grenze) → { url, cut }     unpack(text) → daten oder null     check(daten, …) → nur Bekanntes und Gültiges
 *   qr(text) → Matrix aus 0/1              draw(canvas, text)
 */
(function () {
  "use strict";
  const PAGE = "https://samet04.github.io/AsciiLive/connect/";
  const LAYERS = ["live", "rain", "storm", "snow", "fog", "fireflies", "leaves", "stars"];
  const FX = ["fxScan", "fxCurve", "fxChroma", "fxVignette", "fxGrain", "fxGlitch"];
  const LOOKS = ["original", "ascii", "dicht", "zahlen", "binaer", "buchstaben", "bloecke", "punkte", "mosaik", "raster", "linien", "schraffur", "rauten", "kreuz"];

  // ------------------------------------------------------------------ Packen: JSON → Deflate → Base64 für Adressen
  const to64 = (b) => { let s = ""; for (let i = 0; i < b.length; i += 4096) s += String.fromCharCode.apply(null, b.subarray(i, i + 4096)); return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, ""); };
  const from64 = (s) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
  /** max: höchstens so viele Bytes entpacken, damit ein präparierter Link nicht den Speicher füllt */
  async function through(bytes, stream, max) {
    const w = stream.writable.getWriter(); w.write(bytes).catch(() => {}); w.close().catch(() => {});
    const r = stream.readable.getReader(), parts = []; let n = 0;
    for (;;) { const { done, value } = await r.read(); if (done) break; n += value.length; if (max && n > max) { r.cancel().catch(() => {}); throw new Error("zu groß"); } parts.push(value); }
    const out = new Uint8Array(n); let i = 0; for (const p of parts) { out.set(p, i); i += p.length; } return out;
  }
  async function encode(o) {
    const raw = new TextEncoder().encode(JSON.stringify(o));
    if (window.CompressionStream) return "1" + to64(await through(raw, new CompressionStream("deflate")));
    return "0" + to64(raw);
  }
  async function pack(d, limit) {
    const o = { v: 1, f: d.favs || [], c: d.current || "", s: d.settings || {}, w: {} }, ids = Object.keys(d.values || {}), rank = (i) => (i === o.c ? 0 : o.f.includes(i) ? 1 : 2);
    let code = await encode(o), cut = 0;
    for (const id of ids.sort((a, b) => rank(a) - rank(b))) { // das Wichtigste zuerst, solange der Code noch gut lesbar bleibt
      o.w[id] = d.values[id]; const next = await encode(o);
      if (PAGE.length + 1 + next.length <= limit) code = next; else { delete o.w[id]; cut++; }
    }
    return { url: PAGE + "#" + code, cut };
  }
  async function unpack(text) {
    try {
      let s = String(text).trim(); if (s.length > 20000) return null;
      const m = /[#=]([01][\w-]{8,})(?:$|[&;\s#])/.exec(s); if (m) s = m[1]; if (!/^[01][\w-]{8,}$/.test(s)) return null;
      let b = from64(s.slice(1)); if (s[0] === "1") b = await through(b, new DecompressionStream("deflate"), 300000);
      const o = JSON.parse(new TextDecoder().decode(b)); if (!o || o.v !== 1) return null;
      return { favs: Array.isArray(o.f) ? o.f : [], current: o.c, settings: o.s && typeof o.s === "object" ? o.s : {}, values: o.w && typeof o.w === "object" ? o.w : {} };
    } catch (e) { return null; }
  }

  // ------------------------------------------------------------------ Prüfen: Der Link kann von überall kommen, deshalb zählt nur, was es gibt und was passt
  function value(def, v) {
    if (!def) return undefined;
    if (def.type === "slider") return typeof v === "number" && isFinite(v) ? Math.min(def.max, Math.max(def.min, v)) : undefined;
    if (def.type === "bool") return typeof v === "boolean" ? v : undefined;
    if (def.type === "select") return (def.options || []).some((o) => o.value === v) ? v : undefined;
    if (def.type === "color") return /^#[0-9a-f]{6}$/i.test(v) ? v : undefined;
    if (def.type === "text") return typeof v === "string" ? v.slice(0, 500) : undefined;
    return undefined; // Anordnungen („Mein Desktop“) passen nicht auf das andere Format
  }
  const one = (list) => ({ type: "select", options: list.map((v) => ({ value: v })) }), num = (max) => ({ type: "slider", min: 0, max });
  /** manifest(id) → Manifest eines mitgelieferten Wallpapers oder null */
  function check(d, manifest) {
    const known = (i) => typeof i === "string" && /^[a-z0-9-]{1,60}$/.test(i) && !!manifest(i), extra = Object.assign({ layer: one(["", "none", ...LAYERS]), layerA: num(1.5), mixA: num(1), look: one(LOOKS) }, Object.fromEntries(FX.map((k) => [k, num(1)])));
    const out = { favs: [...new Set(d.favs.filter(known))].slice(0, 300), current: known(d.current) ? d.current : "", values: {}, settings: {} };
    for (const id of Object.keys(d.values).filter(known)) {
      const P = manifest(id).properties || {}, src = d.values[id], o = {}; if (!src || typeof src !== "object") continue;
      for (const k of Object.keys(src)) { if (k === "mix") { if (known(src.mix)) o.mix = src.mix; continue; } const def = Object.prototype.hasOwnProperty.call(P, k) ? P[k] : Object.prototype.hasOwnProperty.call(extra, k) ? extra[k] : null, v = value(def, src[k]); if (v !== undefined) o[k] = v; }
      if (Object.keys(o).length) out.values[id] = o;
    }
    const s = d.settings; if (typeof s.theme === "string" && (s.theme === "" || /^#[0-9a-f]{6}$/i.test(s.theme))) out.settings.theme = s.theme;
    if (typeof s.depth === "number" && s.depth >= 0 && s.depth <= 1.5) out.settings.depth = s.depth; if (typeof s.wx === "boolean") out.settings.wx = s.wx;
    for (const k of ["work", "rest"]) if (Number.isInteger(s[k]) && s[k] >= 1 && s[k] <= 180) out.settings[k] = s[k];
    return out;
  }
  /** Was wirklich auf das andere Gerät passt: Anordnungen und alles Unbekannte bleiben hier */
  function own(values, manifest) { const d = { favs: [], current: "", settings: {}, values }; return check(d, manifest).values; }

  // ------------------------------------------------------------------ QR-Code (Bytes, Fehlerkorrektur L, Größe 1 bis 40)
  const EC = [0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30];
  const BL = [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25];
  const EXP = new Uint8Array(512), LOG = new Uint8Array(256); for (let i = 0, x = 1; i < 255; i++) { EXP[i] = EXP[i + 255] = x; LOG[x] = i; x = (x << 1) ^ (x & 128 ? 0x11d : 0); }
  const mul = (a, b) => (a && b ? EXP[LOG[a] + LOG[b]] : 0);
  /** Module, die für Daten übrig bleiben */
  function room(v) { let n = (16 * v + 128) * v + 64; if (v >= 2) { const a = Math.floor(v / 7) + 2; n -= (25 * a - 10) * a - 55; if (v >= 7) n -= 36; } return n; }
  function qr(text) {
    const data = new TextEncoder().encode(text); let v = 1, cap = 0;
    for (; v <= 40; v++) { cap = Math.floor(room(v) / 8) - EC[v] * BL[v]; if (4 + (v < 10 ? 8 : 16) + data.length * 8 <= cap * 8) break; } if (v > 40) throw new Error("Text zu lang für einen QR-Code");
    // Bits: Modus, Länge, Daten, Füllbytes
    const bits = [], push = (x, n) => { for (let i = n - 1; i >= 0; i--) bits.push((x >> i) & 1); }; push(4, 4); push(data.length, v < 10 ? 8 : 16); for (const b of data) push(b, 8);
    push(0, Math.min(4, cap * 8 - bits.length)); while (bits.length % 8) bits.push(0); const cw = []; for (let i = 0; i < bits.length; i += 8) cw.push(parseInt(bits.slice(i, i + 8).join(""), 2)); for (let p = 0xec; cw.length < cap; p ^= 0xec ^ 0x11) cw.push(p);
    // Reed-Solomon in Blöcken, dann verschränken
    const ne = EC[v], nb = BL[v], total = Math.floor(room(v) / 8), short = nb - (total % nb), len = Math.floor(total / nb) - ne; let gen = [1]; for (let i = 0; i < ne; i++) { const g = new Array(gen.length + 1).fill(0); gen.forEach((c, j) => { g[j] ^= c; g[j + 1] ^= mul(c, EXP[i]); }); gen = g; }
    const D = [], E = []; for (let b = 0, at = 0; b < nb; b++) { const n = len + (b < short ? 0 : 1), d = cw.slice(at, (at += n)), r = new Array(ne).fill(0); for (const x of d) { const f = x ^ r.shift(); r.push(0); for (let i = 0; i < ne; i++) r[i] ^= mul(gen[i + 1], f); } D.push(d); E.push(r); }
    const all = []; for (let i = 0; i <= len; i++) for (const d of D) if (i < d.length) all.push(d[i]); for (let i = 0; i < ne; i++) for (const e of E) all.push(e[i]);
    // Feste Muster
    const N = v * 4 + 17, M = Array.from({ length: N }, () => new Uint8Array(N)), F = Array.from({ length: N }, () => new Uint8Array(N)), put = (x, y, c) => { M[y][x] = c ? 1 : 0; F[y][x] = 1; };
    for (let i = 0; i < N; i++) { put(6, i, i % 2 === 0); put(i, 6, i % 2 === 0); }
    for (const [cx, cy] of [[3, 3], [N - 4, 3], [3, N - 4]]) for (let y = -4; y <= 4; y++) for (let x = -4; x <= 4; x++) { const X = cx + x, Y = cy + y, d = Math.max(Math.abs(x), Math.abs(y)); if (X >= 0 && Y >= 0 && X < N && Y < N) put(X, Y, d !== 2 && d !== 4); }
    if (v > 1) { const n = Math.floor(v / 7) + 2, st = v === 32 ? 26 : Math.ceil((N - 13) / (n * 2 - 2)) * 2, pos = [6]; for (let p = N - 7; pos.length < n; p -= st) pos.splice(1, 0, p); pos.forEach((a, i) => pos.forEach((b, j) => { if ((!i && !j) || (!i && j === n - 1) || (i === n - 1 && !j)) return; for (let y = -2; y <= 2; y++) for (let x = -2; x <= 2; x++) put(a + x, b + y, Math.max(Math.abs(x), Math.abs(y)) !== 1); })); }
    if (v >= 7) { let r = v; for (let i = 0; i < 12; i++) r = (r << 1) ^ ((r >> 11) * 0x1f25); const b = (v << 12) | r; for (let i = 0; i < 18; i++) { const a = N - 11 + (i % 3), c = Math.floor(i / 3), q = (b >> i) & 1; put(a, c, q); put(c, a, q); } }
    const format = (m) => { const d = (1 << 3) | m; let r = d; for (let i = 0; i < 10; i++) r = (r << 1) ^ ((r >> 9) * 0x537); const b = ((d << 10) | r) ^ 0x5412, q = (i) => (b >> i) & 1; for (let i = 0; i <= 5; i++) put(8, i, q(i)); put(8, 7, q(6)); put(8, 8, q(7)); put(7, 8, q(8)); for (let i = 9; i < 15; i++) put(14 - i, 8, q(i)); for (let i = 0; i < 8; i++) put(N - 1 - i, 8, q(i)); for (let i = 8; i < 15; i++) put(8, N - 15 + i, q(i)); put(8, N - 8, 1); };
    format(0); let k = 0; for (let right = N - 1; right >= 1; right -= 2) { if (right === 6) right = 5; for (let i = 0; i < N; i++) for (let j = 0; j < 2; j++) { const x = right - j, y = ((right + 1) & 2) === 0 ? N - 1 - i : i; if (!F[y][x] && k < all.length * 8) { M[y][x] = (all[k >> 3] >> (7 - (k & 7))) & 1; k++; } } }
    // Maske mit den wenigsten störenden Mustern
    const MASK = [(x, y) => (x + y) % 2, (x, y) => y % 2, (x) => x % 3, (x, y) => (x + y) % 3, (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2, (x, y) => ((x * y) % 2) + ((x * y) % 3), (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2, (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2];
    const flip = (m) => { for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) if (!F[y][x] && MASK[m](x, y) === 0) M[y][x] ^= 1; };
    const cost = () => { let p = 0, dark = 0; for (let a = 0; a < 2; a++) for (let y = 0; y < N; y++) { let run = 0, last = -1, h = ""; for (let x = 0; x < N; x++) { const c = a ? M[x][y] : M[y][x]; h += c; if (c === last) { run++; if (run === 5) p += 3; else if (run > 5) p++; } else { last = c; run = 1; } } for (const s of ["10111010000", "00001011101"]) for (let i = h.indexOf(s); i >= 0; i = h.indexOf(s, i + 1)) p += 40; } for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) { dark += M[y][x]; if (x && y && M[y][x] === M[y][x - 1] && M[y][x] === M[y - 1][x] && M[y][x] === M[y - 1][x - 1]) p += 3; } return p + Math.floor(Math.abs(dark * 20 - N * N * 10) / (N * N)) * 10; };
    let best = 0, low = 1e9; for (let m = 0; m < 8; m++) { format(m); flip(m); const c = cost(); if (c < low) { low = c; best = m; } flip(m); } format(best); flip(best); return M;
  }
  /** Zeichnet den Code schwarz auf weiß mit Rand, jedes Modul ganze Bildpunkte groß */
  function draw(canvas, text, size) {
    const M = qr(text), n = M.length + 8, k = Math.max(2, Math.floor((size || 640) / n)); canvas.width = canvas.height = n * k; const g = canvas.getContext("2d"); g.fillStyle = "#fff"; g.fillRect(0, 0, n * k, n * k); g.fillStyle = "#000"; M.forEach((row, y) => row.forEach((c, x) => { if (c) g.fillRect((x + 4) * k, (y + 4) * k, k, k); }));
    return canvas;
  }
  window.AsciiConnect = { LAYERS, pack, unpack, check, own, qr, draw, PAGE };
})();
