/* AsciiExtra – die Schicht über jeder Szene. ascii.js lädt sie nur, wenn sie gebraucht wird.
 *   - Effekte (Eigenschaft layer): rain, storm, snow, fog, fireflies, leaves, stars, live (= das echte Wetter vor der Tür)
 *   - zweite Szene (Eigenschaft mix): läuft in einem eigenen Rahmen und wird aufgehellt darübergelegt
 *   - Uhr des Fokus-Modus
 * Lizenz: CC BY-NC-SA 4.0
 */
(function () {
  "use strict";
  const AW = window.AsciiLive, { sin, cos, min, max, PI, abs, hypot, floor, random, ceil } = Math;
  const FONT = '"Cascadia Mono", Consolas, "DejaVu Sans Mono", monospace';
  const WORDS = { de: ["FOKUS", "PAUSE"], en: ["FOCUS", "BREAK"], tr: ["ODAK", "MOLA"], es: ["ENFOQUE", "PAUSA"], fr: ["FOCUS", "PAUSE"], it: ["FOCUS", "PAUSA"], pt: ["FOCO", "PAUSA"], nl: ["FOCUS", "PAUZE"], pl: ["SKUPIENIE", "PRZERWA"], ru: ["ФОКУС", "ПЕРЕРЫВ"] };
  const DIGIT = ["###|# #|# #|# #|###", " # |## | # | # |###", "###|  #|###|#  |###", "###|  #|###|  #|###", "# #|# #|###|  #|  #", "###|#  |###|  #|###", "###|#  |###|# #|###", "###|  #|  #| # | # ", "###|# #|###|# #|###", "###|# #|###|  #|###"].map((d) => d.split("|"));

  /** Wettercode von Open-Meteo → was darüber zu sehen ist */
  function fromCode(c, wind) {
    const w = AW.clamp((+wind || 0) / 45, 0, 1), o = { rain: 0, snow: 0, fog: 0, thunder: 0, dim: 0, wind: w };
    if (c === 3) o.dim = 0.10; else if (c === 45 || c === 48) o.fog = 1;
    else if (c >= 51 && c <= 57) { o.rain = 0.35; o.dim = 0.10; } else if (c >= 61 && c <= 67) { o.rain = c >= 65 ? 1 : c === 61 ? 0.55 : 0.75; o.dim = 0.16; }
    else if (c >= 71 && c <= 77) { o.snow = c >= 75 ? 1 : 0.65; o.dim = 0.08; } else if (c >= 80 && c <= 82) { o.rain = c === 82 ? 1 : 0.7; o.dim = 0.12; }
    else if (c === 85 || c === 86) { o.snow = c === 86 ? 1 : 0.7; o.dim = 0.08; } else if (c >= 95) { o.rain = 1; o.thunder = 1; o.dim = 0.25; o.wind = max(w, 0.45); }
    return o;
  }
  const NONE = fromCode(0, 0), FIXED = { rain: { ...NONE, rain: 0.8, dim: 0.12, wind: 0.25 }, storm: fromCode(95, 30), snow: { ...NONE, snow: 0.85, wind: 0.2 }, fog: { ...NONE, fog: 1 }, fireflies: { ...NONE, flies: 1 }, leaves: { ...NONE, leaves: 1, wind: 0.35 }, stars: { ...NONE, stars: 1 } };

  window.AsciiExtra = function (props, o) {
    const q = o.query, strength = AW.clamp(props.layerA == null || props.layerA === "" ? 1 : +props.layerA, 0, 1.5), theme = () => (AW.theme ? AW.themes[AW.theme] || AW.theme : "");
    const kind = props.layer && props.layer !== "none" ? props.layer : q.get("wx") === "1" && !window.AsciiLivescape ? "live" : "", hidden = props.layer === "none"; // „kein" schaltet auch das Wetter der App ab
    let want = hidden ? NONE : FIXED[kind] || NONE;
    const now = { rain: 0, snow: 0, fog: 0, thunder: 0, dim: 0, wind: 0, flies: 0, leaves: 0, stars: 0 };
    const c = document.createElement("canvas"); c.style.cssText = "position:fixed;left:0;top:0;width:100%;height:100%;display:none;pointer-events:none;z-index:4"; document.body.appendChild(c); const g = c.getContext("2d");
    const veil = document.createElement("div"); veil.style.cssText = "position:fixed;inset:0;background:#000;opacity:0;pointer-events:none;z-index:3;transition:opacity 2.5s"; document.body.appendChild(veil);
    let W = 0, H = 0, u = 1, time = 0; // u = Größe eines Zeichens
    const size = () => { const k = min(window.devicePixelRatio || 1, o.preview ? 1 : o.mobile ? 1.75 : 1.25); W = c.width = max(1, Math.round(innerWidth * k)); H = c.height = max(1, Math.round(innerHeight * k)); u = max(0.35, min(W, H * 0.9) / (o.mobile || W < H ? 440 : 1080)); sprites.clear(); snowLine = null; };

    // ------------------------------------------------ vorgezeichnete Zeichen
    const sprites = new Map();
    function sprite(key, px, color, text, tail, blur) {
      let e = sprites.get(key); if (e) return e; const t = theme(); if (t) color = t;
      const n = tail || 1, w = ceil(px * 1.5 + 8), h = ceil(px * 0.86 * n + px * 0.8 + 8); e = document.createElement("canvas"); e.width = w; e.height = h; const x = e.getContext("2d");
      x.font = "bold " + px + "px " + FONT; x.textAlign = "center"; x.textBaseline = "middle"; x.fillStyle = color; x.shadowColor = color; x.shadowBlur = blur == null ? px * 0.35 : blur;
      for (let i = 0; i < n; i++) { x.globalAlpha = n === 1 ? 1 : Math.pow((i + 1) / n, 1.6); x.fillText(text[i % text.length], w / 2, px * 0.62 + 4 + i * px * 0.86); }
      sprites.set(key, e); return e;
    }
    const put = (e, x, y, rot, a) => { g.globalAlpha = a; if (rot) { g.setTransform(cos(rot), sin(rot), -sin(rot), cos(rot), x, y); g.drawImage(e, -e.width / 2, -e.height / 2); g.setTransform(1, 0, 0, 1, 0, 0); } else g.drawImage(e, x - e.width / 2, y - e.height / 2); };

    // ------------------------------------------------ Regen, Schnee, Nebel, Blitz
    const drops = [], splash = [], flakes = [], flies = [], leaves = [], stars = [], banks = []; let bolt = null, flash = 0, nextBolt = 2.5, snowLine = null;
    const area = () => AW.clamp(W * H / (u * u) / 900000, 0.35, 1.6);
    function rain(dt, m) {
      const n = Math.round((o.mobile ? 420 : 300) * area() * now.rain * min(1.3, 0.4 + strength * 0.7)); while (drops.length < n) drops.push({ z: random(), x: random() * W * 1.3, y: random() * H - H * 0.2 }); drops.length = min(drops.length, max(n, 0));
      const slant = 0.04 + now.wind * 0.42, tilt = -Math.atan(slant); // Wind drückt nach rechts
      for (const d of drops) {
        const L = d.z < 0.45 ? 0 : d.z < 0.8 ? 1 : 2, px = [9, 13, 18][L] * u, v = [620, 900, 1250][L] * u; d.y += v * dt; d.x += v * slant * dt;
        const X = d.x - AW.tilt.x * [6, 16, 34][L] * u, floorY = H * (0.80 + 0.2 * d.z); let hit = d.y > floorY;
        if (!hit && m.on && L && hypot(X - m.x, d.y - m.y) < 46 * u) { hit = true; d.y = m.y - (46 * u) * 0.8; }
        if (hit) { if (splash.length < 90 && L) for (let i = 0; i < L + 1; i++) splash.push({ x: X, y: min(d.y, floorY), vx: (random() - 0.5) * 150 * u, vy: -(60 + random() * 110) * u, t: 0, z: L }); d.y = -random() * H * 0.25; d.x = random() * W * 1.35 - W * 0.3; d.z = random(); continue; }
        put(sprite("r" + L, px, ["#5d86c9", "#86b4f2", "#cfe4ff"][L], "''||", 4, px * 0.2), X, d.y, tilt, [0.35, 0.55, 0.8][L] * strength);
      }
      for (let i = splash.length; i--;) { const p = splash[i]; p.t += dt; p.vy += 620 * u * dt; p.x += p.vx * dt; p.y += p.vy * dt; if (p.t > 0.38) { splash[i] = splash[splash.length - 1]; splash.pop(); continue; } put(sprite("s" + p.z, (p.z * 3 + 6) * u, "#bcd8ff", p.z > 1 ? "o" : ".", 1), p.x, p.y, 0, (1 - p.t / 0.38) * 0.8 * strength); }
    }
    function snow(dt, m) {
      const n = Math.round(170 * area() * now.snow * min(1.3, 0.4 + strength * 0.7)); while (flakes.length < n) flakes.push({ z: random(), x: random() * W, y: random() * H, p: random() * 7 }); flakes.length = min(flakes.length, n);
      const cw = 11 * u, N = ceil(W / cw) + 1; if (!snowLine || snowLine.length !== N) snowLine = new Float32Array(N);
      for (const d of flakes) {
        const L = d.z < 0.5 ? 0 : d.z < 0.85 ? 1 : 2, v = [46, 74, 112][L] * u; d.y += v * dt; d.x += (sin(time * 0.9 + d.p) * 22 + now.wind * 170 * (0.4 + d.z)) * u * dt;
        if (m.on) { const dx = d.x - m.x, dy = d.y - m.y, r = hypot(dx, dy) || 1, R = 130 * u; if (r < R) { const k = (1 - r / R) * 420 * u * dt; d.x += dx / r * k; d.y += dy / r * k; } }
        const X = ((d.x - AW.tilt.x * [5, 14, 30][L] * u) % (W + 40) + W + 40) % (W + 40) - 20, col = AW.clamp(floor(X / cw), 0, N - 1);
        if (d.y > H - snowLine[col] * u - 4 * u) { if (snowLine[col] < 34 && L) snowLine[col] += 0.9; d.y = -12 * u; d.x = random() * W; d.z = random(); continue; }
        put(sprite("f" + L, [9, 14, 22][L] * u, ["#9db4d8", "#dbe8ff", "#ffffff"][L], [".", "*", "*"][L], 1), X, d.y, d.p + time * 0.4, [0.55, 0.75, 0.9][L] * strength);
      }
      for (let i = 0; i < N; i++) { // liegen gebliebener Schnee, lässt sich mit Maus oder Finger wegwischen
        const a = snowLine[max(0, i - 1)], b = snowLine[min(N - 1, i + 1)]; snowLine[i] += ((a + b) / 2 - snowLine[i]) * min(1, dt * 0.35); if (m.on && abs(m.x - i * cw) < 45 * u && m.y > H - 60 * u) snowLine[i] *= 1 - min(1, dt * 7);
        for (let y = 0; y < snowLine[i]; y += 9) put(sprite("p" + (y > snowLine[i] - 9 ? 1 : 0), 13 * u, y > snowLine[i] - 9 ? "#ffffff" : "#b9cdf0", y > snowLine[i] - 9 ? "*" : "#", 1, 0), i * cw, H - y * u, 0, 0.85 * min(1, now.snow * 2) * strength);
      }
    }
    function fog(dt) {
      if (!banks.length) for (let i = 0; i < 7; i++) { // Schwaden aus Zeichen, einmal gemalt und dann nur verschoben
        const w = 940, h = 230, e = document.createElement("canvas"); e.width = w; e.height = h; const x = e.getContext("2d"); x.font = "12px " + FONT; x.textAlign = "center"; x.fillStyle = theme() || "#c4d2ea"; const wave = AW.noise(31 + i);
        for (let yy = 6; yy < h; yy += 11) for (let xx = 4; xx < w; xx += 7.5) { const f = 1 - hypot((xx - w / 2) / (w / 2), (yy - h / 2) / (h / 2)), v = f * 1.5 * wave.fbm(xx * 0.011, yy * 0.028, 4) - 0.14; if (v > 0) { x.globalAlpha = min(0.5, v * 1.15) * (0.7 + random() * 0.3); x.fillText(".:-~=+".charAt(min(5, floor(v * 11 + random() * 1.5))), xx, yy); } }
        banks.push({ e, x: random() * 1.6 - 0.3, y: 0.38 + i * 0.095, v: 0.006 + random() * 0.012, s: 1.05 + random() * 0.5 });
      }
      for (const b of banks) { b.x += b.v * dt * (1 + now.wind * 5); const w = b.e.width * b.s * u, h = b.e.height * b.s * u; if (b.x * W - w / 2 > W) b.x = -w / 2 / W; g.globalAlpha = min(1, now.fog * strength * (0.75 + 0.25 * sin(time * 0.3 + b.y * 9))); g.drawImage(b.e, b.x * W - w / 2 - AW.tilt.x * b.y * 34 * u, b.y * H - h / 2, w, h); }
    }
    function thunder(dt) {
      nextBolt -= dt; if (nextBolt < 0) { nextBolt = 5 + random() * 11; flash = 1; let x = W * (0.12 + random() * 0.76), y = 0; const p = [[x, y]]; while (y < H * (0.45 + random() * 0.25)) { x += (random() - 0.5) * 74 * u; y += (16 + random() * 26) * u; p.push([x, y]); } bolt = { p, t: 0, seg: [] };
        for (let i = 1; i < p.length; i++) { const a = p[i - 1], b = p[i], n = max(1, Math.round(hypot(b[0] - a[0], b[1] - a[1]) / (11 * u))); for (let j = 0; j < n; j++) bolt.seg.push([a[0] + (b[0] - a[0]) * j / n, a[1] + (b[1] - a[1]) * j / n, Math.atan2(b[1] - a[1], b[0] - a[0]) - PI / 2]); } }
      flash = max(0, flash - dt * 2.6); if (flash > 0) { g.globalAlpha = flash * flash * 0.26 * now.thunder * strength; g.fillStyle = theme() || "#b9ccff"; g.fillRect(0, 0, W, H); }
      if (bolt) { bolt.t += dt; const a = bolt.t < 0.1 ? 1 : bolt.t < 0.17 ? 0.35 : bolt.t < 0.27 ? 1 : max(0, 1 - (bolt.t - 0.27) * 2.4); if (a <= 0) bolt = null; else for (const s of bolt.seg) put(sprite("b", 17 * u, "#e8f0ff", "#", 1, 14 * u), s[0], s[1], s[2], a * now.thunder * strength); }
    }
    // ------------------------------------------------ Glühwürmchen, Blätter, Sternschnuppen
    function lights(dt, m, amount) {
      const n = Math.round(46 * area() * amount); while (flies.length < n) flies.push({ x: random() * W, y: H * (0.25 + random() * 0.75), p: random() * 9, z: random(), vx: 0, vy: 0 }); flies.length = min(flies.length, n);
      for (const d of flies) {
        d.vx += (sin(time * 0.7 + d.p * 5) * 26 * u - d.vx) * dt; d.vy += (cos(time * 0.9 + d.p * 3) * 20 * u - d.vy) * dt; if (m.on) { const dx = m.x - d.x, dy = m.y - d.y, r = hypot(dx, dy) || 1; if (r < 330 * u) { const k = r > 70 * u ? 170 : -260; d.vx += dx / r * k * u * dt; d.vy += dy / r * k * u * dt; } }
        d.x = (d.x + d.vx * dt + W) % W; d.y = AW.clamp(d.y + d.vy * dt, H * 0.08, H * 0.99); const a = Math.pow(max(0, sin(time * (0.8 + d.z) + d.p)), 2); if (a > 0.02) put(sprite("g" + (d.z > 0.6 ? 1 : 0), (d.z > 0.6 ? 19 : 12) * u, d.z > 0.6 ? "#fff0a0" : "#c8ff6a", d.z > 0.6 ? "*" : "o", 1, 15 * u), d.x - AW.tilt.x * d.z * 30 * u, d.y, 0, a * min(1, strength));
      }
    }
    function foliage(dt, m) {
      const n = Math.round(44 * area() * now.leaves); while (leaves.length < n) leaves.push({ x: random() * W * 1.2 - W * 0.2, y: random() * H, z: random(), p: random() * 7, k: floor(random() * 4) }); leaves.length = min(leaves.length, n);
      for (const d of leaves) { d.y += (44 + d.z * 62) * u * dt; d.x += (now.wind * 190 * (0.5 + d.z) + sin(time * 1.4 + d.p) * 60) * u * dt; if (m.on) { const dx = d.x - m.x, dy = d.y - m.y, r = hypot(dx, dy) || 1; if (r < 150 * u) { d.x += dx / r * 330 * u * dt; d.y += dy / r * 330 * u * dt; } } if (d.y > H + 20 * u || d.x > W + 30 * u) { d.y = -20 * u - random() * H * 0.2; d.x = random() * W * 1.2 - W * 0.3; }
        put(sprite("l" + d.k + (d.z > 0.6 ? 1 : 0), (d.z > 0.6 ? 24 : 16) * u, ["#ff8a2a", "#ffc23a", "#ff5a36", "#d8973a"][d.k], "&%@$".charAt(d.k), 1), d.x - AW.tilt.x * d.z * 30 * u, d.y, sin(time * 1.7 + d.p) * 1.2, (0.6 + d.z * 0.4) * min(1, strength)); }
    }
    function shooting(dt) {
      if (random() < dt * 0.55 * now.stars && stars.length < 5) stars.push({ x: random() * W * 0.9, y: random() * H * 0.4, t: 0, v: (620 + random() * 500) * u, a: 0.35 + random() * 0.3 });
      for (let i = stars.length; i--;) { const d = stars[i]; d.t += dt; if (d.t > 1.1) { stars.splice(i, 1); continue; } const k = sin(min(1, d.t / 1.1) * PI); for (let j = 0; j < 13; j++) { const l = d.t * d.v - j * 14 * u; if (l > 0) put(sprite("m" + (j < 2 ? 1 : 0), (j < 2 ? 17 : 12) * u, j < 2 ? "#ffffff" : "#9cc4ff", j < 2 ? "*" : "-", 1), d.x + cos(d.a) * l, d.y + sin(d.a) * l, d.a, k * (1 - j / 13) * min(1, strength)); } }
    }

    // ------------------------------------------------ echtes Wetter
    if (kind === "live") {
      const place = q.get("city"), load = async () => {
        try {
          let at = AW.location, key = at ? at.lat + "," + at.lon : place; if (!key) return; let e = null; try { e = JSON.parse(localStorage.getItem("asciilive-wx") || "null"); } catch (x) { /* kein Speicher */ }
          if (!e || e.key !== key || Date.now() - e.at > 14 * 60000) {
            const get = async (url) => { const r = await fetch(url); if (!r.ok) throw new Error("HTTP " + r.status); return r.json(); };
            if (!at) { const l = await get("https://geocoding-api.open-meteo.com/v1/search?count=1&language=" + AW.lang + "&name=" + encodeURIComponent(place)); if (!l.results || !l.results[0]) return; at = { lat: l.results[0].latitude, lon: l.results[0].longitude }; }
            const w = await get("https://api.open-meteo.com/v1/forecast?latitude=" + at.lat + "&longitude=" + at.lon + "&current=weather_code,wind_speed_10m"); e = { key, at: Date.now(), code: w.current.weather_code, wind: w.current.wind_speed_10m };
            try { localStorage.setItem("asciilive-wx", JSON.stringify(e)); } catch (x) { /* kein Speicher */ }
          }
          want = fromCode(e.code, e.wind);
        } catch (x) { console.warn("AsciiLive: Wetter nicht erreichbar", x); }
      };
      load(); setInterval(() => { if (!AW.paused) load(); }, 5 * 60000);
    }

    // ------------------------------------------------ zweite Szene
    if (props.mix && /^[a-z0-9-]{1,60}$/.test(props.mix) && q.get("mixed") !== "1") {
      const v = new URLSearchParams({ mixed: "1", lang: q.get("lang") || AW.lang }); for (const k of ["mobile", "preview", "theme", "dpr", "depth", "loc"]) if (q.get(k)) v.set(k, q.get(k)); v.set("fpsMax", min(+q.get("fpsMax") || 24, 24));
      const f = document.createElement("iframe"); f.tabIndex = -1; f.src = o.root.replace(/_shared\/$/, "") + props.mix + "/index.html?" + v; f.style.cssText = "position:fixed;inset:0;width:100%;height:100%;border:0;pointer-events:none;mix-blend-mode:screen;opacity:0;z-index:2;transition:opacity 1.2s";
      f.onload = () => { f.style.opacity = AW.clamp(props.mixA == null || props.mixA === "" ? 0.8 : +props.mixA, 0, 1); }; document.body.appendChild(f);
      const say = (AW._child = (d) => { if (f.contentWindow) f.contentWindow.postMessage(d, "*"); }), pause = AW.setPaused; AW.setPaused = (p) => { pause(p); say({ asciilive: "pause", paused: !!p }); };
      const th = AW.setTheme; AW.setTheme = (t) => { th(t); say({ asciilive: "theme", theme: t }); }; f.addEventListener("load", () => say({ asciilive: "pause", paused: AW.paused }));
    }
    const setTheme = AW.setTheme; AW.setTheme = (t) => { setTheme(t); sprites.clear(); banks.length = 0; drawnAt = ""; };

    // ------------------------------------------------ Uhr des Fokus-Modus
    let clock = null, drawnAt = "", joy = 0, last = "";
    function timer(dt) {
      const f = AW.focusNow(); veil.style.opacity = f && f.phase === "work" ? 0.38 : min(0.6, now.dim * strength); if (!f) { if (clock) { clock.remove(); clock = null; } joy = max(0, joy - dt); last = ""; return; }
      if (last === "work" && f.phase === "rest") joy = 1; last = f.phase; joy += ((f.phase === "rest" && !f.held ? 0.8 : 0) - joy) * min(1, dt * 0.5);
      if (!clock) { clock = document.createElement("canvas"); clock.style.cssText = "position:fixed;left:50%;pointer-events:none;z-index:5;transform:translateX(-50%);" + (o.mobile ? "top:66%" : "bottom:9%"); document.body.appendChild(clock); drawnAt = ""; }
      const sec = ceil(f.left), key = sec + f.phase + f.held + innerWidth; if (key === drawnAt) return; drawnAt = key;
      const k = min(3, window.devicePixelRatio || 1), cell = max(3.4, min(innerWidth * 0.56 / 23, o.mobile ? 9.5 : 9)) * (o.preview ? 0.55 : 1), txt = String(floor(sec / 60)).padStart(2, "0") + ":" + String(sec % 60).padStart(2, "0"), cols = [...txt].reduce((a, z) => a + (z === ":" ? 2 : 4), -1), w = cols * cell + cell * 5, h = cell * 1.25 * 5 + cell * 7;
      clock.width = ceil(w * k); clock.height = ceil(h * k); clock.style.width = w + "px"; clock.style.height = h + "px"; const x = clock.getContext("2d"); x.scale(k, k); { const r = x.createRadialGradient(0, 0, 0, 0, 0, 1); r.addColorStop(0, "rgba(0,0,0,0.72)"); r.addColorStop(0.6, "rgba(0,0,0,0.5)"); r.addColorStop(1, "rgba(0,0,0,0)"); x.save(); x.translate(w / 2, h / 2); x.scale(w / 2, h / 2); x.fillStyle = r; x.fillRect(-1, -1, 2, 2); x.restore(); } const col = theme() || (f.phase === "work" ? "#7fb2ff" : "#ffd27a"); x.textAlign = "center"; x.textBaseline = "middle"; x.fillStyle = col; x.shadowColor = col; x.shadowBlur = cell * 1.4; x.globalAlpha = f.held ? 0.45 : 0.95;
      const L = WORDS[AW.lang] || WORDS.en; x.font = "bold " + cell * 1.7 + "px " + FONT; x.fillText([...L[f.phase === "work" ? 0 : 1]].join(" ") + "  " + f.round, w / 2, cell * 1.6);
      x.font = "bold " + cell * 2 + "px " + FONT; let X = cell * 3; const put1 = (cx, cy, i) => x.fillText("#%@&#8$#".charAt((cx * 3 + cy * 5 + i * 7) % 8), X + cx * cell, cell * 4.1 + cy * cell * 1.25);
      [...txt].forEach((z, i) => { if (z === ":") { if (sec % 2 === 0 || f.held) { put1(0, 1, i); put1(0, 3, i); } X += cell * 2; return; } DIGIT[+z].forEach((row, y) => [...row].forEach((p, xx) => { if (p === "#") put1(xx, y, i); })); X += cell * 4; });
      const N = 22, done = 1 - f.left / f.total; x.shadowBlur = cell * 0.6; x.font = cell * 1.35 + "px " + FONT; x.fillText("[" + "=".repeat(Math.round(done * N)) + "-".repeat(N - Math.round(done * N)) + "]", w / 2, h - cell * 1.1);
    }

    if (kind === "live" && AW.weather) want = fromCode(AW.weather.code, AW.weather.wind);
    size(); addEventListener("resize", () => { size(); drawnAt = ""; });
    return {
      frame(dt, mouse, mw, mh) {
        time += dt; timer(dt);
        if (AW._child) { AW._child({ asciilive: "mouse", fx: mouse.px / mw, fy: mouse.py / mh, inside: mouse.inside, down: mouse.down }); if (AW.depth) AW._child({ asciilive: "tilt", x: AW.tilt.x / AW.depth, y: AW.tilt.y / AW.depth }); }
        const k = min(1, dt * 0.9); for (const e in now) now[e] += ((want[e] || 0) - now[e]) * k; for (const e in now) if (now[e] < 0.004 && !want[e]) now[e] = 0;
        const on = now.rain + now.snow + now.fog + now.thunder + now.flies + now.leaves + now.stars + (joy > 0.02 ? joy : 0) > 0; if (!on) { if (c.style.display !== "none") c.style.display = "none"; return; } if (c.style.display !== "block") c.style.display = "block";
        g.globalAlpha = 1; g.clearRect(0, 0, W, H); const m = { on: mouse.inside && (mouse.active || mouse.down), x: mouse.px / mw * W, y: mouse.py / mh * H };
        if (now.stars) shooting(dt); if (now.thunder) thunder(dt); if (now.fog) fog(dt); if (now.rain) rain(dt, m); if (now.snow) snow(dt, m); if (now.leaves) foliage(dt, m); const fl = max(now.flies, joy); if (fl > 0.02) lights(dt, m, fl); g.globalAlpha = 1;
      },
      /** Wettercode und Wind von der Windows-App */
      weather() { if (kind === "live" && AW.weather) want = fromCode(AW.weather.code, AW.weather.wind); },
      /** für Tests */
      set(name) { want = FIXED[name] || NONE; for (const e in now) now[e] = want[e] || 0; },
    };
  };
  window.AsciiExtra.fromCode = fromCode;
})();
