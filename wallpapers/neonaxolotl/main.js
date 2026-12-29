// Neon-Axolotl – paddelt deiner Maus hinterher und fächelt mit den Kiemen. Klick: Ein Futterkrümel sinkt herab, er schnappt danach und pustet Blasen.
(function () {
  "use strict";
  const AW = window.AsciiLive, { sin, cos, hypot, min, max, PI, abs, exp } = Math, { lerp, mix, sm } = window.AsciiNeon;
  const TONES = { rosa: ["#ff5a9e", "#0b0310", [1.0, 0.26, 0.52], [1.0, 0.70, 0.80], [1.0, 0.16, 0.34]], lagune: ["#28d2dc", "#02090e", [0.04, 0.62, 0.78], [0.56, 1.0, 0.96], [1.0, 0.36, 0.62]], gold: ["#ffb428", "#0b0703", [1.0, 0.48, 0.06], [1.0, 0.86, 0.46], [1.0, 0.26, 0.20]], violett: ["#9650ff", "#070313", [0.46, 0.20, 1.0], [0.86, 0.68, 1.0], [0.24, 0.92, 1.0]] };
  let N, S, GILL, TAIL;
  AW.run({
    colorMode: "rgb", props: { fontSize: 16, glow: 0.6, speed: 1, color: "rosa", size: 1, code: true },
    init(s) {
      N = AsciiNeon(s, TONES, { seed: 21, step: 7.2 }); if (!N.ok) return; const { R, W } = N, r = R.rnd;
      const keep = N.dark; N.dark = N.hot; GILL = N.quill((u) => 0.30 * Math.pow(sin(min(1, u * 0.86 + 0.14) * PI), 0.6) * (0.8 + 0.2 * sin(u * 34)), 0.085, 26, 10); N.dark = keep; TAIL = N.quill((u) => 0.5 * Math.pow(1 - u, 0.35) * (0.5 + u), 0.09, 20, 10);
      S = { x: W * 0.5, y: 480, a: -0.6, v: 40, q: Array.from({ length: 15 }, (_, i) => [W * 0.5 - i * 26, 480 + i * 12]), ph: 0, food: [], gulp: 0, blink: 3, bub: Array.from({ length: 30 }, () => [r() * W, r() * 1000, r(), r() * 7]) };
      // Seegras und Kiesgrund
      for (let i = 0; i < W / 15; i++) { const x0 = i * 15 + r() * 14, h = 40 + r() ** 2 * 210, g = r(), lean = (r() - 0.5) * 40; for (let y = 0; y < h; y += 9) { const u = y / h; R.still(x0 + lean * u * u + sin(u * 4 + i) * 6, 1004 - y, 12 - u * 3, -0.2 + sin(u * 5 + i) * 0.4, u > 0.9 ? "'" : "|/\\"[(i + (y / 9 | 0)) % 3], ...mix([0.02, 0.42, 0.38], N.light, g * 0.35 * u), 0.22 + 0.5 * g, u * 13, 0.3); } }
      for (let i = 0; i < W / 9; i++) R.still(r() * W, 978 + r() * 24, 11 + r() * 7, 0, r() < 0.5 ? "o" : "*", ...mix(N.dark, N.light, r()), 0.15 + r() * 0.35, 0, 0.3);
    },
    frame(s, t, dt) {
      if (!N.ok || !N.begin(t, dt)) return; dt = N.dt; const { R, W } = N, k = N.k * 1.3, r = R.rnd;
      for (const c of N.clicks) if (S.food.length < 6) { S.food.push([c[0], c[1], r() * 6]); N.ring(c[0], c[1], 60, N.light, 0.9, "o"); }
      for (const f of S.food) { f[1] = min(950, f[1] + 34 * dt); f[0] += sin(t * 2 + f[2]) * 9 * dt; R.free(f[0], f[1], 24, f[2] + t, "*", 1, 0.92, 0.6, 1.2); R.free(f[0], f[1], 70, 0, R.soft, 1, 0.7, 0.3, 0.8); }
      const f = S.food[0], g = f || N.goal, d = N.steer(S, g[0], g[1], (f ? 330 : 190) * (0.6 + 0.4 * k), f ? 3.4 : 2.0, f ? 0 : 120 * k); S.y = AW.clamp(S.y, 70, 930); S.x = AW.clamp(S.x, -20, W + 20);
      if (f && d < 62 * k) { S.food.shift(); S.gulp = 1; N.sparks(f[0], f[1], 16, 150, N.light, 1.5, { ch: "o°o.".replace("°", "O"), g: -120, size: 15 }); N.ring(f[0], f[1], 110, N.hot, 0.9); }
      S.gulp = max(0, S.gulp - dt * 1.4); S.ph += dt * (2.2 + S.v * 0.022); if (t > S.blink) S.blink = t + 2.5 + r() * 4; const blink = S.blink - t < 0.13;

      const ca = cos(S.a), sa = sin(S.a), L = 25 * k; S.q[0][0] = S.x; S.q[0][1] = S.y; N.drag(S.q, L); const amp = (i) => max(0, i - 3) * (1.1 + S.v * 0.016) * k, P = S.q.map((p, i) => { const a = S.q[max(0, i - 1)], b = S.q[min(14, i + 1)], dx = a[0] - b[0], dy = a[1] - b[1], l = hypot(dx, dy) || 1, o = sin(S.ph - i * 0.55) * amp(i); return [p[0] - dy / l * o, p[1] + dx / l * o, dx / l, dy / l]; });
      const H = (x, y) => [S.x + (x * ca - y * sa) * k, S.y + (x * sa + y * ca) * k], cap = (a, b, ra, rb, c, g2, z, o) => R.cap([a[0], a[1]], [b[0], b[1]], ra * k, rb * k, c, { k: g2, z, ...o });
      // Schwanzflosse oben und unten, Rumpf
      for (let i = 0; i < 7; i++) { const p = P[7 + i], q = P[min(14, 8 + i)], w = (30 - abs(i - 2.6) * 5) * k; for (const sd of [-1, 1]) R.patch([p[0], p[1]], [(q[0] - p[0]) * 2.1 - p[3] * sd * w * 0.5, (q[1] - p[1]) * 2.1 + p[2] * sd * w * 0.5], [-p[3] * w * 1.7, p[2] * w * 1.7], 0.62, [0.8, 0.8, 0.8], TAIL); }
      const rad = [44, 47, 47, 46, 45, 43, 40, 35, 29, 23, 18, 14, 10, 7, 4]; for (let i = 1; i < 14; i++) cap(P[i], P[i + 1], rad[i], rad[i + 1], i & 1 ? mix(N.dark, N.light, 0.28).map((c) => c * 0.85) : mix(N.dark, N.light, 0.18).map((c) => c * 0.85), 0.55, 0.52 + i * 0.002, { len: 25 * k });
      for (let i = 2; i < 9; i++) cap([P[i][0] - 0.5, P[i][1]], [P[i][0] + 0.5, P[i][1]], 7 - i * 0.4, 7 - i * 0.4, N.white, 0.9, 0.46, { len: 1 });
      // Beine mit Zehen
      for (const [i, w0] of [[2, 0], [7, PI]]) for (const sd of [-1, 1]) { const p = P[i], w = sin(S.ph * 0.9 + w0 + (sd > 0 ? PI : 0)) * 0.55, a = Math.atan2(p[3], p[2]) + sd * (1.75 + w * 0.5), r0 = rad[i] * k * 0.72, x = p[0] - p[3] * sd * r0, y = p[1] + p[2] * sd * r0, e = [x + cos(a) * 34 * k, y + sin(a) * 34 * k], a2 = a - sd * 0.55, h = [e[0] + cos(a2) * 24 * k, e[1] + sin(a2) * 24 * k]; cap([x, y], e, 15, 11, N.dark, 0.7, 0.58, { len: 34 * k }); cap(e, h, 11, 9, N.dark, 0.7, 0.57, { len: 24 * k }); for (let j = -1; j <= 2; j++) { const b = a2 + (j - 0.5) * 0.42; cap(h, [h[0] + cos(b) * 17 * k, h[1] + sin(b) * 17 * k], 4.6, 2.6, N.light, 0.8, 0.56, { len: 17 * k }); } }
      // Kiemen: drei Federn auf jeder Seite, die fächeln
      for (const sd of [-1, 1]) for (let i = 0; i < 3; i++) { const fan = sin(t * 2.4 + i * 0.8 + sd) * 0.13 + S.gulp * 0.25 * sin(t * 22), a = S.a + sd * (PI - 0.98 + i * -0.48 + fan), o = H(-18 + i * 13, sd * (44 + i * 5)), l = (104 - abs(i - 1) * 12) * k; R.patch(o, [cos(a) * l, sin(a) * l], [-sin(a) * l * 0.95, cos(a) * l * 0.95], 0.42 + i * 0.004, [1.15, 1.15, 1.15], GILL); cap(o, [o[0] + cos(a) * l * 0.72, o[1] + sin(a) * l * 0.72], 6.5, 2.5, N.hot, 0.8, 0.40 + i * 0.004, { len: 70 * k }); }
      // Kopf: breit und rund, weit auseinander stehende Augen, Lächeln
      const c1 = mix(N.dark, N.light, 0.34).map((c) => c * 0.85); cap(H(-6, -22), H(-6, 22), 53, 53, c1, 0.5, 0.36, { len: 44 * k }); cap(H(26, -20), H(26, 20), 39, 39, mix(N.dark, N.light, 0.44).map((c) => c * 0.85), 0.5, 0.33, { len: 40 * k });
      for (const sd of [-1, 1]) { const e = H(24, sd * 45); R.cap(e, [e[0] + 0.4, e[1]], 11.5 * k, 11.5 * k, [0.02, 0.02, 0.03], { k: 0, z: 0.28, len: 1, a: blink ? 0 : 1 }); if (!blink) { R.free(e[0] - 3 * k, e[1] - 4 * k, 12 * k + 3, 0, "@", 1, 1, 1, 1.5); } else R.free(e[0], e[1], 16 * k, S.a, "=", ...N.hot, 1); const b = H(38, sd * 26); R.free(b[0], b[1], 40 * k, 0, R.soft, ...N.hot, 1.4); }
      for (let i = 0; i <= 14; i++) { const u = i / 7 - 1, o = S.gulp > 0.3 ? 9 * sin(S.gulp * 9) : 0, e = H(58 - u * u * 11 + o * (1 - u * u), u * 24); R.free(e[0], e[1], 12 * k + 2, S.a + PI / 2 + u * 0.7, "=", ...N.hot, 1.3); }
      // Blasen im Wasser
      S.bub.forEach((b, i) => { b[1] -= (26 + b[2] * 50) * dt; b[0] += sin(t * 1.3 + b[3]) * 12 * dt; if (b[1] < -20) { b[1] = 1010; b[0] = r() * W; } R.free(b[0], b[1], 9 + b[2] * 12, 0, b[2] > 0.5 ? "o" : ".", ...N.light, 0.2 + b[2] * 0.4); }); if (r() < dt * 0.7) N.sparks(...H(66, 0), 3, 40, N.light, 2.4, { ch: "oo.", g: -90, size: 13 });
      N.end([[S.x, S.y, 250 * k, 0.8], [N.goal[0], N.goal[1], 120, N.user ? 0.5 : 0]]);
    },
  });
})();
