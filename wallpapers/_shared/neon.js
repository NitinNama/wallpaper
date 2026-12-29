/* AsciiNeon – gemeinsames Handwerkszeug der neueren Neon-Wesen (braucht rig.js): Farben, Maus oder eigener Weg, Funken, Ringe, Wirbelsäulen.
 *
 *   N = AsciiNeon(s, TONES, { step, wander });    // im init; TONES: { name: [Kennfarbe, Grund, dunkel, hell, Akzent] }
 *   if (!N.begin(t, dt)) return;                    // Ziel in N.goal, Klicks in N.clicks, N.user = jemand ist da
 *   ... N.R.cap(...) ...; N.end([[x, y, radius, stärke], ...]);
 */
(function () {
  "use strict";
  const AW = window.AsciiLive, { sin, cos, hypot, atan2, min, max, PI, abs, exp, sqrt } = Math;
  const lerp = (a, b, k) => a + (b - a) * k, mix = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k], sm = (e) => { e = e < 0 ? 0 : e > 1 ? 1 : e; return e * e * (3 - 2 * e); }, wrap = (a) => atan2(sin(a), cos(a));

  window.AsciiNeon = function (s, tones, opt) {
    opt = opt || {}; const first = Object.keys(tones)[0], T = tones[s.props.color] || tones[first], R = AsciiRig(s, Object.assign({ bg: T[1], tint: T[0], step: 7.6, seed: 11, backMax: 3200, freeMax: 3200 }, opt)); if (!R.ok) return { ok: false, begin() { return false; } };
    const r = R.rnd, W = R.W, bits = [], rings = [], N = {
      ok: true, R, W, T, dark: T[2], light: T[3], hot: T[4], white: mix(T[3], [1, 1, 1], 0.6), tall: W < 800, k: AW.clamp(+s.props.size || 1, 0.5, 1.6) * AW.clamp(W / 1000, 0.62, 1), goal: [W / 2, 500], clicks: [], user: false, last: -99, next: 4, t: 0,
      begin(t, dt) {
        s.clear(); const m = s.mouse; N.t = t; N.dt = dt = min(dt, 0.08); R.begin(t); N.m = R.mouse(); N.speed = m.active ? hypot(m.vx, m.vy) : 0; N.down = m.down; if (m.active || m.clicks.length) N.last = t; N.user = t - N.last < 8; N.clicks = m.clicks.length ? [N.m] : [];
        if (N.user) { N.goal = N.m; N.next = t + 9; } else { N.goal = opt.wander ? opt.wander(t) : [W * (0.5 + (W < 800 ? 0.24 : 0.36) * sin(t * 0.21)), 480 + 260 * sin(t * 0.33 + 1)]; if (t > N.next) { N.next = t + 9 + r() * 9; N.clicks = [opt.auto ? opt.auto(t) : [W * (0.2 + r() * 0.6), 200 + r() * 600]]; } }
        return true;
      },
      sparks(x, y, n, v, c, life, o) { o = o || {}; for (let i = 0; i < n && bits.length < 420; i++) { const a = o.a == null ? r() * 6.283 : o.a + (r() - 0.5) * (o.spread || 1), q = v * (0.25 + r() * 0.85); bits.push([x, y, cos(a) * q, sin(a) * q, life * (0.5 + r() * 0.7), 0, c, (o.size || 12) * (0.7 + r() * 0.6), o.ch ? o.ch[(r() * o.ch.length) | 0] : "*+:=.x"[(r() * 6) | 0], r() * 6, o.g || 0, o.drag == null ? 2 : o.drag]); } },
      ring(x, y, size, c, life, ch) { rings.push([x, y, size, c, life || 1.4, 0, ch || "="]); if (rings.length > 14) rings.shift(); },
      stars(n, bottom, avoid) { for (let i = 0; i < n * W / 1000; i++) { const x = r() * W, y = r() * bottom, b = r(); if (!avoid || !avoid(x, y)) R.still(x, y, 7 + b * 7, 0, b > 0.78 ? "+" : ".", 0.8, 0.88, 1, 0.18 + b * 0.62, 0); } },
      /** Mondscheibe aus Zeichen (im init), gemalt mit moon(x, y, farbe, stärke) */
      disc(rad, step) { const hs = (n) => { const x = sin(n * 127.1) * 43758.5; return x - Math.floor(x); }, ns = (x, y) => { const i = Math.floor(x), j = Math.floor(y), f = x - i, g = y - j; return lerp(lerp(hs(i + j * 57), hs(i + 1 + j * 57), f), lerp(hs(i + j * 57 + 57), hs(i + 58 + j * 57), f), g); }, out = []; step = step || 14.5; for (let y = -rad; y <= rad; y += step) for (let x = -rad; x <= rad; x += step) if (hypot(x, y) < rad) out.push([x, y, 0.6 * ns(x * 0.013 + 9, y * 0.013 + 4) + 0.4 * ns(x * 0.035 + 2, y * 0.035)]); out.r = rad; out.s = step; return out; },
      moon(d, x, y, c, a) { for (const q of d) R.back(x + q[0], y + q[1], d.s, 0, q[2] > 0.58 ? "%" : q[2] > 0.42 ? "+" : ".", c[0], c[1], c[2], a * (0.20 + 0.72 * q[2] ** 1.4)); R.back(x, y, d.r * 3.8, 0, R.soft, c[0], c[1], c[2], a * 0.07); },
      /** Feder, Flosse, Haarsträhne: h(u) = halbe Breite, streifen = Dichte der Rippen */
      quill(h, step, ribs, size) { const f = R.shape((u, v) => { if (u > 1) return null; const w = h(u); if (abs(v) > w) return null; const e = abs(v) / w, core = abs(v) < step * 0.55, edge = e > 0.72 || u > 0.92, b = sin(u * ribs) > 0.3, c = core ? mix(N.light, [1, 1, 1], 0.25) : edge ? mix(N.dark, N.light, 0.75) : N.dark.map((q) => q * (b ? 0.75 : 0.3)); return [...c, core ? 0 : v > 0 ? 0.7 : -0.7, 1, R.pick(core ? "=-" : edge ? "~=+" : "/|:")]; }, step); f.size = size || 10.5; return f; },
      /** Kopf bewegt sich, der Rest zieht nach: q = Liste [x, y], Abstand L */
      drag(q, L) { for (let i = 1; i < q.length; i++) { const dx = q[i][0] - q[i - 1][0], dy = q[i][1] - q[i - 1][1], d = hypot(dx, dy) || 1, l = typeof L === "number" ? L : L[i]; q[i][0] = q[i - 1][0] + dx / d * l; q[i][1] = q[i - 1][1] + dy / d * l; } return q; },
      /** weich zu einem Ziel schwimmen: o = {x, y, a, v} */
      steer(o, gx, gy, speed, turn, near) { const dt = N.dt, dx = gx - o.x, dy = gy - o.y, d = hypot(dx, dy), da = wrap(atan2(dy, dx) - o.a), want = d < near ? 0.12 : min(1, (d - near) / 260 + 0.25) * (0.35 + 0.65 * max(0, cos(da))); o.v = lerp(o.v, want * speed, min(1, dt * 2.6)); o.w = lerp(o.w || 0, d < near * 0.7 ? 0.35 * sin(N.t * 0.5) : AW.clamp(da * 2.2, -1, 1) * turn, min(1, dt * 4)); o.a += o.w * dt; o.x += cos(o.a) * o.v * dt; o.y += sin(o.a) * o.v * dt; return d; },
      eye(x, y, rad, lx, ly, z, c, blink) { const g = N.goal, dx = g[0] - x, dy = g[1] - y, d = hypot(dx, dy) || 1, q = rad * 0.34 * min(1, d / 160), op = blink ? 0.12 : 1; R.cap([x - 0.2, y], [x + 0.2, y], rad, rad, c || [1, 1, 1], { k: 0.5, z, len: 1, a: 1 }); R.cap([x + dx / d * q, y + dy / d * q], [x + dx / d * q + 0.4, y + dy / d * q], rad * 0.62 * op, rad * 0.62 * op, [0.02, 0.02, 0.03], { k: 0, z: z - 0.004, len: 1 }); if (!blink) R.free(x + dx / d * q - rad * 0.2, y + dy / d * q - rad * 0.22, max(10, rad * 0.62), 0, "@", 1, 1, 1, 1.2); },
      fx() {
        const dt = N.dt; for (let i = bits.length; i--;) { const b = bits[i]; b[5] += dt; if (b[5] > b[4]) { bits[i] = bits[bits.length - 1]; bits.pop(); continue; } const e = exp(-dt * b[11]); b[2] *= e; b[3] = b[3] * e + b[10] * dt; b[0] += b[2] * dt; b[1] += b[3] * dt; const a = 1 - b[5] / b[4]; R.free(b[0], b[1], b[7], b[9] + b[5] * 3, b[8], b[6][0], b[6][1], b[6][2], a * 1.1); }
        for (let i = rings.length; i--;) { const q = rings[i]; q[5] += dt; if (q[5] > q[4]) { rings.splice(i, 1); continue; } const a = q[5] / q[4], rr = q[2] * (1 - (1 - a) ** 2), n = Math.round(AW.clamp(rr * 0.42, 10, 120)); for (let j = 0; j < n; j++) { const w = j / n * 6.283; R.free(q[0] + cos(w) * rr, q[1] + sin(w) * rr, 13, w + PI / 2, q[6], q[3][0], q[3][1], q[3][2], (1 - a) ** 1.5); } }
      },
      end(spots) { N.fx(); const S = (spots || []).slice(0, 3); while (S.length < 3) S.push([0, 0, 1, 0]); R.spots = S; R.end(); },
    };
    return N;
  };
  Object.assign(window.AsciiNeon, { lerp, mix, sm, wrap });
})();
