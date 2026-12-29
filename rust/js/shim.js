// The browser as wallpapers see it. Everything here stands on the functions of the host in `__native` (see src/page.rs).
// Written for the engines of the host: Chakra (ES2017) and QuickJS.
(function (N, W, H, DPR, HREF, LANG, GL_CONST) {
  "use strict";
  const G = typeof globalThis === "object" ? globalThis : (0, eval)("this");
  const hide = (o, k, v) => Object.defineProperty(o, k, { value: v, writable: true, configurable: true, enumerable: false });
  const noop = () => {};

  // ---------------------------------------------------------------- Newer parts of the language
  const poly = (o, k, f) => { if (!o[k]) hide(o, k, f); };
  hide(G, "globalThis", G);
  poly(Array.prototype, "at", function (i) { i = Math.trunc(i) || 0; return this[i < 0 ? this.length + i : i]; });
  poly(Array.prototype, "flat", function (d) { const o = []; d = d === undefined ? 1 : d; for (const v of this) if (Array.isArray(v) && d > 0) o.push(...v.flat(d - 1)); else o.push(v); return o; });
  poly(Array.prototype, "flatMap", function (f, t) { return this.map(f, t).flat(); });
  poly(Array.prototype, "findLast", function (f) { for (let i = this.length - 1; i >= 0; i--) if (f(this[i], i, this)) return this[i]; });
  poly(Array.prototype, "findLastIndex", function (f) { for (let i = this.length - 1; i >= 0; i--) if (f(this[i], i, this)) return i; return -1; });
  poly(Array.prototype, "toSorted", function (f) { return this.slice().sort(f); });
  poly(Array.prototype, "toReversed", function () { return this.slice().reverse(); });
  poly(Object, "fromEntries", (l) => { const o = {}; for (const e of l) o[e[0]] = e[1]; return o; });
  poly(Object, "hasOwn", (o, k) => Object.prototype.hasOwnProperty.call(o, k));
  if (/a/g.flags !== "g") Object.defineProperty(RegExp.prototype, "flags", { get() { return (this.global ? "g" : "") + (this.ignoreCase ? "i" : "") + (this.multiline ? "m" : "") + (this.unicode ? "u" : "") + (this.sticky ? "y" : ""); }, configurable: true });
  poly(String.prototype, "at", function (i) { i = Math.trunc(i) || 0; return this[i < 0 ? this.length + i : i]; });
  poly(String.prototype, "trimStart", String.prototype.trimLeft);
  poly(String.prototype, "trimEnd", String.prototype.trimRight);
  poly(String.prototype, "replaceAll", function (a, b) { return a instanceof RegExp ? this.replace(a, b) : typeof b === "function" ? this.split(a).join(b(a)) : this.split(a).join(b); });
  poly(String.prototype, "matchAll", function (r) { const s = String(this), q = new RegExp(r.source, "g" + (r.ignoreCase ? "i" : "") + (r.multiline ? "m" : "") + (r.unicode ? "u" : "")), o = []; let m; while ((m = q.exec(s))) { o.push(m); if (m[0] === "") q.lastIndex++; } return o[Symbol.iterator](); });
  poly(Promise.prototype, "finally", function (f) { return this.then((v) => Promise.resolve(f()).then(() => v), (e) => Promise.resolve(f()).then(() => { throw e; })); });
  poly(Promise, "allSettled", (l) => Promise.all([...l].map((p) => Promise.resolve(p).then((value) => ({ status: "fulfilled", value }), (reason) => ({ status: "rejected", reason })))));

  // ---------------------------------------------------------------- Helpers for src/rewrite.rs
  const letters = new Map();
  /** Something with `length` and an index: arrays as they are, collections copied, generators one element per look at `length`. */
  hide(G, "__list", (x) => {
    if (Array.isArray(x) || ArrayBuffer.isView(x)) return x;
    if (typeof x === "string") {
      let l = letters.get(x);
      if (!l) { l = Array.from(x); if (letters.size > 2000) letters.clear(); if (x.length < 200) letters.set(x, l); }
      return l;
    }
    if (/Map|Set|Array/.test(Object.prototype.toString.call(x))) return Array.from(x);
    const it = x[Symbol.iterator](); let n = 0;
    return { get length() { const r = it.next(); if (r.done) return -1; if (n) delete this[n - 1]; this[n++] = r.value; return n; } };
  });
  hide(G, "__row", (x) => (Array.isArray(x) || typeof x === "string" || ArrayBuffer.isView(x) ? x : Array.from(x)));

  // ---------------------------------------------------------------- Console, time, events
  const show = (v) => { if (typeof v === "string") return v; if (v instanceof Error) return v.stack && String(v.stack).includes(v.message) ? String(v.stack) : v + "\n" + (v.stack || ""); try { return JSON.stringify(v) || String(v); } catch (e) { return String(v); } };
  const say = (level) => (...a) => N.log(level + a.map(show).join(" "));
  G.console = { log: say(""), info: say(""), debug: noop, warn: say("Warning: "), error: say("Error: "), time: noop, timeEnd: noop, table: say(""), assert: noop, trace: noop };
  G.performance = { now: N.now, timeOrigin: Date.now(), mark: noop, measure: noop };
  G.Event = class Event { constructor(type, o) { this.type = type; Object.assign(this, o); this.defaultPrevented = false; } preventDefault() { this.defaultPrevented = true; } stopPropagation() {} stopImmediatePropagation() { this._stop = true; } };
  G.CustomEvent = class CustomEvent extends G.Event {};
  function events(o) {
    const list = {};
    o.addEventListener = (t, f, opt) => { if (f) (list[t] || (list[t] = [])).push({ f, once: opt && opt.once }); };
    o.removeEventListener = (t, f) => { list[t] = (list[t] || []).filter((e) => e.f !== f); };
    o.dispatchEvent = (e) => {
      const l = (list[e.type] || []).slice();
      if (typeof o["on" + e.type] === "function") l.push({ f: o["on" + e.type] });
      for (const q of l) { if (e._stop) break; if (q.once) o.removeEventListener(e.type, q.f); guard(() => (typeof q.f === "function" ? q.f.call(o, e) : q.f.handleEvent(e))); }
      return !e.defaultPrevented;
    };
    return o;
  }
  const guard = (f) => { try { return f(); } catch (e) { N.fail(show(e)); } };

  // ---------------------------------------------------------------- Timers and frames. The host calls pump() and sleeps until the returned time.
  const timers = new Map();
  let nextId = 1, frames = [], due = 0;
  const timer = (f, ms, args, every) => { ms = Math.max(1, +ms || 0); const id = nextId++; timers.set(id, { f, args, at: N.now() + ms, every: every ? Math.max(4, ms) : 0 }); return id; };
  G.setTimeout = (f, ms, ...a) => timer(f, ms, a, false);
  G.setInterval = (f, ms, ...a) => timer(f, ms, a, true);
  G.clearTimeout = G.clearInterval = (id) => { timers.delete(id); };
  G.queueMicrotask = (f) => { Promise.resolve().then(f); };
  G.requestAnimationFrame = (f) => { const id = nextId++; if (!frames.length && N.now() > due + G.__frameMs * 2) due = N.now(); frames.push({ id, f }); return id; };
  G.cancelAnimationFrame = (id) => { frames = frames.filter((f) => f.id !== id); };
  G.requestIdleCallback = (f) => G.setTimeout(() => f({ didTimeout: false, timeRemaining: () => 10 }), 1);
  /** Time between frames in ms. ascii.js sets it to the wanted rate, so nothing wakes up in between. */
  G.__frameMs = 1000 / 60;
  const pump = () => {
    let now = N.now();
    for (const [id, t] of [...timers]) {
      if (t.at > now + 0.5 || !timers.has(id)) continue;
      if (t.every) t.at = Math.max(t.at + t.every, now); else timers.delete(id);
      guard(() => t.f(...t.args));
    }
    now = N.now();
    if (frames.length && now >= due - 0.5) {
      const l = frames, at = now > due + G.__frameMs ? now : due;
      frames = []; due = at + G.__frameMs;
      for (const q of l) guard(() => q.f(at));
      flush();
    }
    let next = frames.length ? due : Infinity;
    timers.forEach((t) => { if (t.at < next) next = t.at; });
    return next;
  };

  // ---------------------------------------------------------------- Addresses, storage, files
  G.URLSearchParams = class URLSearchParams {
    constructor(s) {
      this._l = [];
      if (typeof s === "string") for (const q of s.replace(/^\?/, "").split("&")) { if (!q) continue; const i = q.indexOf("="), d = (x) => { x = x.replace(/\+/g, " "); try { return decodeURIComponent(x); } catch (e) { return x; } }; this._l.push(i < 0 ? [d(q), ""] : [d(q.slice(0, i)), d(q.slice(i + 1))]); }
      else if (s) for (const k in s) this._l.push([k, String(s[k])]);
    }
    get(k) { const e = this._l.find((q) => q[0] === k); return e ? e[1] : null; }
    getAll(k) { return this._l.filter((q) => q[0] === k).map((q) => q[1]); }
    has(k) { return this._l.some((q) => q[0] === k); }
    set(k, v) { this.delete(k); this._l.push([k, String(v)]); }
    append(k, v) { this._l.push([k, String(v)]); }
    delete(k) { this._l = this._l.filter((q) => q[0] !== k); }
    forEach(f) { this._l.forEach((q) => f(q[1], q[0], this)); }
    entries() { return this._l[Symbol.iterator](); }
    [Symbol.iterator]() { return this._l[Symbol.iterator](); }
    toString() { return this._l.map((q) => encodeURIComponent(q[0]) + "=" + encodeURIComponent(q[1])).join("&"); }
  };
  G.URL = class URL {
    constructor(u, base) {
      u = String(u);
      let m = /^([a-z][a-z0-9+.-]*:)(?:\/\/([^/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?$/i.exec(u);
      if (!m) {
        if (!base) throw new TypeError("Invalid URL: " + u);
        const b = new URL(String(base)), q = /^([^?#]*)(\?[^#]*)?(#.*)?$/.exec(u);
        m = [u, b.protocol, b.host, q[1] ? (q[1][0] === "/" ? q[1] : b.pathname.replace(/[^/]*$/, "") + q[1]) : b.pathname, q[2] || (q[1] ? "" : b.search), q[3]];
      }
      this.protocol = m[1].toLowerCase(); this.host = m[2] || ""; this.hash = m[5] || "";
      this.hostname = this.host.replace(/:\d+$/, ""); this.port = (/:(\d+)$/.exec(this.host) || [, ""])[1];
      const out = [];
      for (const p of (m[3] || "").split("/")) { if (p === "..") out.length > 1 && out.pop(); else if (p !== ".") out.push(p); }
      this.pathname = out.join("/") || "/";
      this.searchParams = new G.URLSearchParams(m[4] || "");
      this._raw = m[4] || ""; this._was = this.searchParams.toString();
    }
    get search() { const s = this.searchParams.toString(); return s === this._was ? this._raw : s ? "?" + s : ""; }
    set search(v) { this.searchParams = new G.URLSearchParams(v); this._was = null; }
    get origin() { return this.protocol + "//" + this.host; }
    get href() { return this.origin + this.pathname + this.search + this.hash; }
    toString() { return this.href; }
  };
  G.URL.createObjectURL = (b) => b._url || "blob:none"; G.URL.revokeObjectURL = noop;
  const here = new G.URL(HREF);
  const go = (u) => N.go(new G.URL(String(u), HREF).href);
  G.location = { href: HREF, search: here.search, hash: here.hash, hostname: here.hostname, host: here.host, origin: here.origin, pathname: here.pathname, protocol: here.protocol, reload: () => go(HREF), replace: go, assign: go, toString: () => HREF };
  /** Path of a file next to the page as the host reads it, or null for other addresses */
  const local = (u) => { const q = new G.URL(String(u), HREF); return q.host === here.host || q.hostname === "media.asciilive.example" ? decodeURIComponent(q.pathname) : null; };

  const storage = (save) => {
    let m = {};
    if (save) try { m = JSON.parse(N.loadStorage() || "{}"); } catch (e) { m = {}; }
    const keep = () => { if (save) N.saveStorage(JSON.stringify(m)); };
    return { getItem: (k) => (k in m ? m[k] : null), setItem(k, v) { m[k] = String(v); keep(); }, removeItem(k) { delete m[k]; keep(); }, clear() { m = {}; keep(); }, key: (i) => Object.keys(m)[i] || null, get length() { return Object.keys(m).length; } };
  };
  G.localStorage = storage(true); G.sessionStorage = storage(false);

  const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  G.atob = (s) => { let o = "", b = 0, n = 0; for (const c of String(s)) { const v = B64.indexOf(c); if (v < 0) continue; b = (b << 6 | v) & 0xffffff; n += 6; if (n >= 8) { n -= 8; o += String.fromCharCode(b >> n & 255); } } return o; };
  G.btoa = (s) => { let o = ""; for (let i = 0; i < s.length; i += 3) { const a = s.charCodeAt(i), b = s.charCodeAt(i + 1), c = s.charCodeAt(i + 2); o += B64[a >> 2] + B64[(a & 3) << 4 | b >> 4] + (i + 1 < s.length ? B64[(b & 15) << 2 | c >> 6] : "=") + (i + 2 < s.length ? B64[c & 63] : "="); } return o; };

  // Blobs only stand for a file next to the page
  G.Blob = class Blob { constructor(parts, o) { this.type = (o && o.type) || ""; const p = (parts || [])[0]; this._url = p && p._url; } arrayBuffer() { return Promise.resolve(this); } };
  class Response {
    constructor(url, status, body, size) { this.url = url; this.status = status; this.ok = status >= 200 && status < 300; this._b = body; this.headers = { get: (k) => (size >= 0 && /^content-length$/i.test(k) ? String(size) : null) }; this.body = null; }
    text() { return Promise.resolve(this._b || ""); }
    json() { return this.text().then(JSON.parse); }
    blob() { const b = new G.Blob(); b._url = this.url; return Promise.resolve(b); }
  }
  const requests = new Map();
  G.fetch = (u) => new Promise((ok, no) => {
    const file = local(u);
    if (file !== null && /\.(mp4|m4v|mov|webm|mkv|ogv|gif|webp)$/i.test(file)) { const n = N.size(file); ok(new Response(String(u), n < 0 ? 404 : 200, "", n)); return; }
    if (file !== null) { const t = N.read(file); ok(new Response(String(u), t === null ? 404 : 200, t)); return; }
    const id = nextId++; requests.set(id, { ok, no, u: String(u) }); N.http(id, String(u));
  });
  const answered = (id, status, body) => { const r = requests.get(id); requests.delete(id); if (r) status ? r.ok(new Response(r.u, status, body)) : r.no(new TypeError("Failed to fetch")); };

  // ---------------------------------------------------------------- Canvas 2D
  const CAP = { butt: 0, round: 1, square: 2 }, JOIN = { miter: 0, round: 1, bevel: 2 }, BASE = { alphabetic: 1, middle: 1, top: 1, bottom: 1, hanging: 1, ideographic: 1 };
  let active = null; // context whose arrays the host currently uses
  const use = (c) => { if (active !== c) { active = c; N.cRegs(c._s, c._p); } };
  class Gradient { constructor(kind, a) { this._g = N.cGradient(kind, ...a); } addColorStop(o, c) { N.cStop(this._g, o, c); } }
  const style = (v) => (v instanceof Gradient ? v._g : v);
  const measured = new Map(), metrics = new Float64Array(7);
  G.ImageData = class ImageData { constructor(a, b, c) { if (typeof a === "number") { this.width = a; this.height = b; this.data = new Uint8ClampedArray(a * b * 4); } else { this.data = a; this.width = b; this.height = c || a.length / 4 / b; } } };

  class Context2D {
    constructor(canvas) { this.canvas = canvas; this._p = new Float64Array(700); this._reset(); }
    _reset() {
      // Matrix, alpha, line width, cap, join, miter limit, smoothing
      this._s = new Float64Array([1, 0, 0, 1, 0, 0, 1, 1, 0, 0, 10, 1]); this._n = 0; this._st = []; this._clip = false; this._x = this._y = 0;
      this._fill = this._stroke = "#000000"; this.font = "10px sans-serif"; this.textAlign = "start"; this._base = "alphabetic"; this.globalCompositeOperation = "source-over"; this.filter = "none"; this.imageSmoothingQuality = "low";
      if (active === this) active = null;
    }
    get _id() { return this.canvas._native(); }
    get fillStyle() { return this._fill; } set fillStyle(v) { if (v != null) this._fill = v; }
    get strokeStyle() { return this._stroke; } set strokeStyle(v) { if (v != null) this._stroke = v; }
    get textBaseline() { return this._base; } set textBaseline(v) { if (BASE[v]) this._base = v; }
    get globalAlpha() { return this._s[6]; } set globalAlpha(v) { if (v >= 0 && v <= 1) this._s[6] = v; }
    get lineWidth() { return this._s[7]; } set lineWidth(v) { if (v > 0) this._s[7] = v; }
    get lineCap() { return Object.keys(CAP)[this._s[8]]; } set lineCap(v) { if (v in CAP) this._s[8] = CAP[v]; }
    get lineJoin() { return Object.keys(JOIN)[this._s[9]]; } set lineJoin(v) { if (v in JOIN) this._s[9] = JOIN[v]; }
    get miterLimit() { return this._s[10]; } set miterLimit(v) { if (v > 0) this._s[10] = v; }
    get imageSmoothingEnabled() { return this._s[11] !== 0; } set imageSmoothingEnabled(v) { this._s[11] = v ? 1 : 0; }
    isContextLost() { return false; }
    getContextAttributes() { return { alpha: true }; }
    save() { this._st.push({ s: this._s.slice(), f: this._fill, k: this._stroke, t: this.font, a: this.textAlign, b: this._base, o: this.globalCompositeOperation, c: this._clip }); this._clip = false; }
    restore() { const q = this._st.pop(); if (!q) return; if (this._clip) N.cClip(this._id, -2); this._s.set(q.s); this._fill = q.f; this._stroke = q.k; this.font = q.t; this.textAlign = q.a; this._base = q.b; this.globalCompositeOperation = q.o; this._clip = q.c; }
    reset() { this._reset(); this.clearRect(0, 0, this.canvas.width, this.canvas.height); }
    // Transformation
    transform(a, b, c, d, e, f) { const s = this._s, A = s[0], B = s[1], C = s[2], D = s[3]; s[0] = A * a + C * b; s[1] = B * a + D * b; s[2] = A * c + C * d; s[3] = B * c + D * d; s[4] += A * e + C * f; s[5] += B * e + D * f; }
    setTransform(a, b, c, d, e, f) { const s = this._s; if (typeof a === "object") { s[0] = a.a; s[1] = a.b; s[2] = a.c; s[3] = a.d; s[4] = a.e; s[5] = a.f; } else if (a === undefined) { s[0] = s[3] = 1; s[1] = s[2] = s[4] = s[5] = 0; } else { s[0] = a; s[1] = b; s[2] = c; s[3] = d; s[4] = e; s[5] = f; } }
    resetTransform() { this.setTransform(1, 0, 0, 1, 0, 0); }
    getTransform() { const s = this._s; return { a: s[0], b: s[1], c: s[2], d: s[3], e: s[4], f: s[5] }; }
    translate(x, y) { const s = this._s; s[4] += s[0] * x + s[2] * y; s[5] += s[1] * x + s[3] * y; }
    scale(x, y) { const s = this._s; s[0] *= x; s[1] *= x; s[2] *= y; s[3] *= y; }
    rotate(r) { const c = Math.cos(r), s = Math.sin(r); this.transform(c, s, -s, c, 0, 0); }
    // Path, stored in device pixels as [kind, x, y, …]
    _room(n) { if (this._n + n > this._p.length) { const p = new Float64Array(this._p.length * 2); p.set(this._p); this._p = p; if (active === this) active = null; } }
    _pt(k, x, y) { const s = this._s, p = this._p; p[k] = s[0] * x + s[2] * y + s[4]; p[k + 1] = s[1] * x + s[3] * y + s[5]; }
    beginPath() { this._n = 0; }
    moveTo(x, y) { this._room(3); this._p[this._n] = 0; this._pt(this._n + 1, x, y); this._n += 3; this._x = this._sx = x; this._y = this._sy = y; }
    lineTo(x, y) { if (!this._n) return this.moveTo(x, y); this._room(3); this._p[this._n] = 1; this._pt(this._n + 1, x, y); this._n += 3; this._x = x; this._y = y; }
    quadraticCurveTo(a, b, x, y) { if (!this._n) this.moveTo(a, b); this._room(5); const n = this._n; this._p[n] = 2; this._pt(n + 1, a, b); this._pt(n + 3, x, y); this._n += 5; this._x = x; this._y = y; }
    bezierCurveTo(a, b, c, d, x, y) { if (!this._n) this.moveTo(a, b); this._room(7); const n = this._n; this._p[n] = 3; this._pt(n + 1, a, b); this._pt(n + 3, c, d); this._pt(n + 5, x, y); this._n += 7; this._x = x; this._y = y; }
    closePath() { if (!this._n) return; this._room(1); this._p[this._n++] = 4; this._x = this._sx; this._y = this._sy; }
    rect(x, y, w, h) { this.moveTo(x, y); this.lineTo(x + w, y); this.lineTo(x + w, y + h); this.lineTo(x, y + h); this.closePath(); this.moveTo(x, y); }
    roundRect(x, y, w, h, r) { r = Math.min(Array.isArray(r) ? r[0] : r || 0, Math.abs(w / 2), Math.abs(h / 2)); this.moveTo(x + r, y); this.arcTo(x + w, y, x + w, y + h, r); this.arcTo(x + w, y + h, x, y + h, r); this.arcTo(x, y + h, x, y, r); this.arcTo(x, y, x + w, y, r); this.closePath(); }
    arc(x, y, r, a, b, ccw) { this.ellipse(x, y, r, r, 0, a, b, ccw); }
    ellipse(x, y, rx, ry, rot, a, b, ccw) {
      const T = Math.PI * 2; let d = b - a;
      if (ccw) { if (d <= -T) d = -T; else { d = d % T; if (d > 0) d -= T; } } else if (d >= T) d = T; else { d = d % T; if (d < 0) d += T; }
      const n = Math.max(1, Math.ceil(Math.abs(d) / (Math.PI / 2) - 1e-9)), st = d / n, k = 4 / 3 * Math.tan(st / 4), cr = Math.cos(rot), sr = Math.sin(rot);
      const P = (c, s) => [x + c * rx * cr - s * ry * sr, y + c * rx * sr + s * ry * cr];
      let c = Math.cos(a), s = Math.sin(a), p = P(c, s);
      if (this._n) this.lineTo(p[0], p[1]); else this.moveTo(p[0], p[1]);
      for (let i = 1; i <= n; i++) { const c2 = Math.cos(a + st * i), s2 = Math.sin(a + st * i), q = P(c - s * k, s + c * k), r = P(c2 + s2 * k, s2 - c2 * k); p = P(c2, s2); this.bezierCurveTo(q[0], q[1], r[0], r[1], p[0], p[1]); c = c2; s = s2; }
    }
    arcTo(x1, y1, x2, y2, r) {
      if (!this._n) this.moveTo(x1, y1);
      const a = [this._x - x1, this._y - y1], b = [x2 - x1, y2 - y1], la = Math.hypot(a[0], a[1]), lb = Math.hypot(b[0], b[1]), cr = a[0] * b[1] - a[1] * b[0];
      if (!la || !lb || !r || Math.abs(cr) < 1e-9) return this.lineTo(x1, y1);
      const ang = Math.acos(Math.max(-1, Math.min(1, (a[0] * b[0] + a[1] * b[1]) / la / lb))), t = r / Math.tan(ang / 2), h = r / Math.sin(ang / 2);
      const p = [x1 + a[0] / la * t, y1 + a[1] / la * t], q = [x1 + b[0] / lb * t, y1 + b[1] / lb * t], m = [a[0] / la + b[0] / lb, a[1] / la + b[1] / lb], lm = Math.hypot(m[0], m[1]), c = [x1 + m[0] / lm * h, y1 + m[1] / lm * h];
      this.arc(c[0], c[1], r, Math.atan2(p[1] - c[1], p[0] - c[0]), Math.atan2(q[1] - c[1], q[0] - c[0]), cr > 0);
    }
    // Drawing
    fill(rule) { const id = this._id; use(this); N.cFill(id, this._n, style(this._fill), this.globalCompositeOperation, rule === "evenodd"); this.canvas._new = true; }
    stroke() { const id = this._id; use(this); N.cStroke(id, this._n, style(this._stroke), this.globalCompositeOperation); this.canvas._new = true; }
    clip() { const id = this._id; use(this); if (this._st.length && !this._clip) { N.cClip(id, -1); this._clip = true; } N.cClip(id, this._n); }
    fillRect(x, y, w, h) { const id = this._id; use(this); N.cRect(id, x, y, w, h, style(this._fill), this.globalCompositeOperation); this.canvas._new = true; }
    clearRect(x, y, w, h) { const id = this._id; use(this); N.cRect(id, x, y, w, h, null, ""); this.canvas._new = true; }
    strokeRect(x, y, w, h) { const p = this._p.slice(0, this._n), n = this._n; this._n = 0; this.rect(x, y, w, h); this.stroke(); this._p.set(p); this._n = n; }
    fillText(t, x, y) { const id = this._id; use(this); N.cText(id, String(t), x, y, this.font, this.textAlign, this._base, style(this._fill), this.globalCompositeOperation); this.canvas._new = true; }
    strokeText(t, x, y) { const f = this._fill; this._fill = this._stroke; this.fillText(t, x, y); this._fill = f; }
    measureText(t) {
      t = String(t); const key = this.font + "\0" + this.textAlign + "\0" + this._base + "\0" + t; let m = measured.get(key); if (m) return m;
      N.cMeasure(t, this.font, this.textAlign, this._base, metrics);
      m = { width: metrics[0], actualBoundingBoxLeft: metrics[1], actualBoundingBoxRight: metrics[2], actualBoundingBoxAscent: metrics[3], actualBoundingBoxDescent: metrics[4], fontBoundingBoxAscent: metrics[5], fontBoundingBoxDescent: metrics[6] };
      if (measured.size > 3000) measured.clear(); measured.set(key, m); return m;
    }
    drawImage(i, a, b, c, d, e, f, g, h) {
      if (i instanceof Video) { // Windows makes the picture smaller, but keeps its proportions; the outermost pixels may be half black
        const w = i.videoWidth, q = i.videoHeight; if (!w || !c || !d || i._id < 0) return;
        const k = Math.min(1, Math.max(Math.abs(c) / w, Math.abs(d) / q)), p = Math.ceil(w * k), r = Math.ceil(q * k), v = N.vPicture(i._id, p, r), o = k < 1 ? 0.5 : 0; if (v < 0) return;
        use(this); N.cImage(this._id, v, o, o, p - 2 * o, r - 2 * o, a, b, c, d, this.globalCompositeOperation); this.canvas._new = true; return;
      }
      const src = i._native ? i._native() : -1; if (src < 0) return; const w = i.naturalWidth || i.videoWidth || i.width, q = i.naturalHeight || i.videoHeight || i.height, id = this._id; use(this);
      if (e !== undefined) N.cImage(id, src, a, b, c, d, e, f, g, h, this.globalCompositeOperation);
      else N.cImage(id, src, 0, 0, w, q, a, b, c === undefined ? w : c, d === undefined ? q : d, this.globalCompositeOperation);
      this.canvas._new = true;
    }
    createImageData(w, h) { return typeof w === "object" ? new G.ImageData(w.width, w.height) : new G.ImageData(Math.abs(w), Math.abs(h)); }
    getImageData(x, y, w, h) { const d = new G.ImageData(w, h); N.cRead(this._id, x, y, w, h, d.data); return d; }
    putImageData(d, x, y) { N.cWrite(this._id, x, y, d.width, d.height, d.data); this.canvas._new = true; }
    createLinearGradient(...a) { return new Gradient(0, a); }
    createRadialGradient(...a) { return new Gradient(1, a); }
    createPattern() { return "rgba(0,0,0,0)"; }
    setLineDash() {} getLineDash() { return []; }
  }

  // ---------------------------------------------------------------- WebGL
  function makeGL(canvas, version, opt) {
    const st = canvas.style, visible = canvas._on || /position:\s*(fixed|absolute)/.test(st.cssText || "") || !!st.position;
    const id = N.glNew(visible, !opt || opt.depth !== false);
    if (id < 0) return null;
    const gl = Object.create(GL_CONST), size = (d, off, n) => (d instanceof ArrayBuffer ? new Uint8Array(d, off || 0) : off || n ? d.subarray(off || 0, n ? (off || 0) + n : undefined) : d);
    N.glFunctions(gl, id);
    const data = gl.bufferData, sub = gl.bufferSubData, back = gl.getBufferSubData;
    gl.bufferData = (t, d, u, off, n) => data(t, typeof d === "number" ? d : size(d, off, n), u);
    gl.bufferSubData = (t, o, d, off, n) => sub(t, o, size(d, off, n));
    gl.getBufferSubData = (t, o, d) => back(t, o, d);
    const pic = (q) => (q._native ? q._native() : -1);
    gl.texImage2D = (...a) => { if (a.length > 6) gl._texImage2D(...a); else if (a[5] && a[5].data) gl._texImage2D(a[0], a[1], a[2], a[5].width, a[5].height, 0, a[3], a[4], a[5].data); else if (a[5]) gl._texCanvas(a[0], a[1], a[2], a[3], a[4], pic(a[5])); };
    gl.texSubImage2D = (...a) => { if (a.length > 7) gl._texSubImage2D(...a); else if (a[6] && a[6].data) gl._texSubImage2D(a[0], a[1], a[2], a[3], a[6].width, a[6].height, a[4], a[5], a[6].data); else if (a[6]) gl._texSubCanvas(a[0], a[1], a[2], a[3], a[4], a[5], pic(a[6])); };
    // The surface knows these formats without asking
    gl.getExtension = (n) => (/^(EXT_color_buffer|OES_texture_float|OES_texture_half_float|OES_element_index_uint|OES_standard_derivatives|EXT_texture_filter_anisotropic)/.test(n) ? { HALF_FLOAT_OES: 0x140b, TEXTURE_MAX_ANISOTROPY_EXT: 0x84fe, MAX_TEXTURE_MAX_ANISOTROPY_EXT: 0x84ff } : null);
    gl.getSupportedExtensions = () => ["EXT_color_buffer_float", "OES_texture_float_linear"];
    gl.getContextAttributes = () => Object.assign({ alpha: false, antialias: false, depth: false }, opt);
    gl.isContextLost = () => false; gl.canvas = canvas;
    gl.getShaderPrecisionFormat = () => ({ rangeMin: 127, rangeMax: 127, precision: 23 });
    Object.defineProperty(gl, "drawingBufferWidth", { get: () => canvas.width }); Object.defineProperty(gl, "drawingBufferHeight", { get: () => canvas.height });
    canvas._gl = id; if (canvas._on) N.glShow(id, canvas.width, canvas.height);
    return gl;
  }

  // ---------------------------------------------------------------- Elements
  const page = []; // canvases that belong to the page
  class Element {
    constructor(tag) { this.tagName = tag.toUpperCase(); this.style = { cssText: "", setProperty(k, v) { this[k] = v; }, removeProperty(k) { delete this[k]; } }; this.children = []; this.parentNode = null; this.dataset = {}; this.className = ""; this.id = ""; this.textContent = ""; this.innerHTML = ""; this.classList = { add: noop, remove: noop, toggle: noop, contains: () => false }; events(this); }
    get clientWidth() { return G.innerWidth; } get clientHeight() { return G.innerHeight; } get offsetWidth() { return G.innerWidth; } get offsetHeight() { return G.innerHeight; }
    get isConnected() { return !!this._on; }
    getBoundingClientRect() { return { left: 0, top: 0, x: 0, y: 0, width: G.innerWidth, height: G.innerHeight, right: G.innerWidth, bottom: G.innerHeight }; }
    appendChild(e) { if (e.parentNode) e.remove(); this.children.push(e); e.parentNode = this; if (this._on) e._attach(); return e; }
    append(...l) { l.forEach((e) => typeof e === "object" && this.appendChild(e)); } prepend(...l) { this.append(...l); }
    insertBefore(e) { return this.appendChild(e); } removeChild(e) { e.remove(); return e; }
    remove() { if (this.parentNode) this.parentNode.children = this.parentNode.children.filter((q) => q !== this); this.parentNode = null; this._detach(); }
    replaceWith(e) { const p = this.parentNode; this.remove(); if (p) p.appendChild(e); }
    setAttribute(k, v) { this[k] = v; } getAttribute(k) { return k in this ? this[k] : null; } removeAttribute(k) { delete this[k]; } hasAttribute(k) { return k in this; }
    querySelector() { return null; } querySelectorAll() { return []; } focus() {} blur() {}
    _attach() { this._on = true; this.children.forEach((e) => e._attach()); }
    _detach() { this._on = false; this.children.forEach((e) => e._detach()); }
  }
  class Canvas extends Element {
    constructor() { super("canvas"); this._w = 300; this._h = 150; this._id = -1; this._gl = -1; }
    get width() { return this._w; } set width(v) { this._size(v, this._h); }
    get height() { return this._h; } set height(v) { this._size(this._w, v); }
    _size(w, h) {
      this._w = Math.max(0, w | 0); this._h = Math.max(0, h | 0);
      if (this._gl >= 0) { if (this._on) N.glShow(this._gl, this._w, this._h); return; }
      if (this._id >= 0) N.cSize(this._id, this._w, this._h);
      if (this._c) this._c._reset();
    }
    _native() { if (this._id < 0) this._id = N.cNew(this._w, this._h); return this._id; }
    getContext(kind, opt) {
      if (this._c) return kind === this._k ? this._c : null;
      const c = kind === "2d" ? new Context2D(this) : /^(experimental-)?webgl2?$/.test(kind) ? makeGL(this, kind, opt) : null;
      if (c) { this._c = c; this._k = kind; }
      return c;
    }
    _attach() { super._attach(); if (!page.includes(this)) page.push(this); if (this._gl >= 0) N.glShow(this._gl, this._w, this._h); }
    _detach() { super._detach(); const i = page.indexOf(this); if (i >= 0) page.splice(i, 1); if (this._gl >= 0) N.glShow(this._gl, 0, 0); }
    toDataURL() { return "data:,"; } toBlob(f) { f(null); }
    transferControlToOffscreen() { return this; }
  }
  class Picture extends Element {
    constructor() { super("img"); this._id = -1; this.width = this.height = this.naturalWidth = this.naturalHeight = 0; this.complete = false; }
    get src() { return this._src || ""; }
    set src(v) {
      this._src = String(v); this.complete = false;
      const file = /^data:/.test(this._src) ? this._src : local(v), r = file === null ? null : N.image(file);
      this._ok = !!r; if (r) { this._id = r[0]; this.width = this.naturalWidth = r[1]; this.height = this.naturalHeight = r[2]; }
      G.setTimeout(() => { this.complete = true; this.dispatchEvent(new G.Event(r ? "load" : "error")); }, 0);
    }
    decode() { return this._ok ? Promise.resolve() : Promise.reject(new Error("The source image cannot be decoded.")); }
    _native() { return this._id; }
  }
  /** Only what video.js needs. The state is asked for as long as somebody waits for it. */
  class Video extends Element {
    constructor() { super("video"); this._id = -1; this._rate = 1; this._muted = true; this._vol = 1; this.preload = "auto"; this._seek = false; }
    get src() { return this._src || ""; }
    set src(v) {
      if (this._id >= 0) N.vSet(this._id, 6, 0);
      this._src = String(v); this._was = 0; const file = v ? local(v) : null; this._id = file === null ? -1 : N.vOpen(file);
      if (v) this._watch();
    }
    _watch() {
      if (this._timer) return;
      const look = () => {
        this._timer = 0; const s = this.readyState, was = this._was, say = (t) => this.dispatchEvent(new G.Event(t));
        if (this._id < 0 || N.vGet(this._id, 6)) { if (this._src) say("error"); return; }
        this._was = s; if (was < 1 && s >= 1) say("loadedmetadata"); if (was < 2 && s >= 2) say("loadeddata");
        if (this._seek && !N.vGet(this._id, 7) && s >= 2) { this._seek = false; say("seeked"); }
        if (this._was < 2 || this._seek) this._timer = G.setTimeout(look, 15);
      };
      this._timer = G.setTimeout(look, 15);
    }
    _get(k) { return this._id < 0 ? 0 : N.vGet(this._id, k); }
    get readyState() { return this._get(0); } get videoWidth() { return this._get(1); } get videoHeight() { return this._get(2); }
    get duration() { return this._get(4); } get ended() { return !!this._get(5); }
    get currentTime() { return this._get(3); } set currentTime(v) { if (this._id >= 0) { N.vSet(this._id, 0, v); this._seek = true; this._watch(); } }
    get playbackRate() { return this._rate; } set playbackRate(v) { if (v !== this._rate) N.vSet(this._id, 1, this._rate = v); }
    get muted() { return this._muted; } set muted(v) { v = !!v; if (v !== this._muted) { this._muted = v; if (this._id >= 0) N.vSet(this._id, 2, v ? 1 : 0); } }
    get volume() { return this._vol; } set volume(v) { if (v !== this._vol) { this._vol = v; if (this._id >= 0) N.vSet(this._id, 3, v); } }
    play() { if (this._id >= 0) N.vSet(this._id, 4, 0); return Promise.resolve(); } pause() { if (this._id >= 0) N.vSet(this._id, 5, 0); }
  }
  /** Animated GIF and WebP. The frames stay packed until they are drawn. */
  G.ImageDecoder = class ImageDecoder {
    constructor(o) { const f = local(o.data._url), a = f === null ? null : N.aOpen(f); if (!a) throw new Error("The source image cannot be decoded."); this._a = a; this.completed = Promise.resolve(); this.tracks = { ready: this.completed, selectedTrack: { frameCount: a.length - 3 } }; }
    decode(o) { const a = this._a, k = o.frameIndex; return Promise.resolve({ image: { width: a[1], height: a[2], duration: a[k + 3] * 1e6, close: noop, _native: () => N.aPicture(a[0], k) } }); }
  };
  G.createImageBitmap = (i) => Promise.resolve(i);
  class Script extends Element {
    constructor() { super("script"); this.src = ""; }
    _attach() { super._attach(); const f = this.src ? local(this.src) : null; G.setTimeout(() => { const ok = this.src ? f !== null && N.script(f) : (guard(() => (0, eval)(this.textContent)), true); this.dispatchEvent(new G.Event(ok ? "load" : "error")); }, 0); }
  }
  G.Image = Picture; G.HTMLCanvasElement = Canvas; G.HTMLImageElement = Picture; G.HTMLElement = Element;
  const element = (tag) => { tag = String(tag).toLowerCase(); return tag === "canvas" ? new Canvas() : tag === "img" ? new Picture() : tag === "video" ? new Video() : tag === "script" ? new Script() : new Element(tag); };
  const body = new Element("body"), html = new Element("html"), head = new Element("head"); body._on = head._on = html._on = true; html.children.push(head, body);
  const scripts = [];
  G.document = events({
    createElement: element, createElementNS: (_, t) => element(t), createTextNode: (t) => { const e = new Element("text"); e.textContent = t; return e; }, body, head, documentElement: html, hidden: false, visibilityState: "visible", readyState: "loading", title: "", fonts: { ready: Promise.resolve(), load: () => Promise.resolve([]), add: noop, check: () => true },
    querySelector: (q) => { const m = /script\[src\*="([^"]+)"\]/.exec(q); if (m) return scripts.find((s) => s.src.includes(m[1])) || null; return /^canvas/.test(q) ? page[0] || null : q === "body" ? body : q === "html" ? html : q === "head" ? head : null; },
    querySelectorAll: () => [], getElementById: () => null, getElementsByTagName: (t) => (t === "canvas" ? page : t === "body" ? [body] : []), get scripts() { return scripts; },
  });

  // ---------------------------------------------------------------- Window
  hide(G, "window", G); hide(G, "self", G); hide(G, "parent", G); hide(G, "top", G);
  events(G);
  G.innerWidth = W / DPR; G.innerHeight = H / DPR; G.devicePixelRatio = DPR;
  G.outerWidth = G.innerWidth; G.outerHeight = G.innerHeight; G.screen = { width: G.innerWidth, height: G.innerHeight, availWidth: G.innerWidth, availHeight: G.innerHeight };
  G.navigator = { language: LANG, languages: [LANG], userAgent: "AsciiLive", platform: "Win32", hardwareConcurrency: 4, onLine: true, maxTouchPoints: 0 };
  G.matchMedia = () => events({ matches: false, media: "" });
  G.getComputedStyle = (e) => e.style; G.scrollTo = noop; G.focus = noop; G.close = noop; G.open = () => null; G.alert = noop;
  G.postMessage = (d) => { G.setTimeout(() => G.dispatchEvent(new G.Event("message", { data: d, source: null, origin: G.location.origin })), 0); };
  const web = events({ postMessage: (m) => N.post(JSON.stringify(m)) });
  G.chrome = { webview: web };
  G.structuredClone = (v) => JSON.parse(JSON.stringify(v));
  G.crypto = { getRandomValues(a) { for (let i = 0; i < a.length; i++) a[i] = Math.random() * 4294967296; return a; }, randomUUID: () => "xxxxxxxx-xxxx-4xxx-8xxx-xxxxxxxxxxxx".replace(/x/g, () => (Math.random() * 16 | 0).toString(16)) };

  /** Pages without ascii.js draw on their own 2D canvas: hand finished pictures to the window */
  function flush() { for (const c of page) if (c._new && c._k === "2d" && !c._engine) { c._new = false; N.blit(c._native()); } }

  hide(G, "__native", N);
  // Functions for the host
  return {
    pump, answered,
    loaded(path) { scripts.push({ src: G.location.origin + path }); },
    message(json) { web.dispatchEvent(new G.Event("message", { data: JSON.parse(json) })); },
    post(json) { G.dispatchEvent(new G.Event("message", { data: JSON.parse(json), source: null })); },
    resize(w, h, dpr) { G.innerWidth = w / dpr; G.innerHeight = h / dpr; G.devicePixelRatio = dpr; G.dispatchEvent(new G.Event("resize")); },
    ready() { G.document.readyState = "complete"; for (const t of ["DOMContentLoaded", "readystatechange"]) G.document.dispatchEvent(new G.Event(t)); G.dispatchEvent(new G.Event("DOMContentLoaded")); G.dispatchEvent(new G.Event("load")); },
    pause(p) { if (G.AsciiLive) G.AsciiLive.setPaused(p); G.document.hidden = p; G.document.visibilityState = p ? "hidden" : "visible"; G.document.dispatchEvent(new G.Event("visibilitychange")); },
  };
})
