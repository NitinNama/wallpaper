// Neon-Schildkröte – gleitet mit weiten Flossenschlägen hinter der Maus her. Klick: Eine Lichtwelle läuft Platte für Platte über ihren Panzer, und kleine Schildkröten schlüpfen los.
(function () {
  "use strict";
  const AW = window.AsciiLive, { sin, cos, hypot, atan2, min, max, PI, abs, sqrt } = Math, { lerp, mix, sm } = window.AsciiNeon;
  const TONES = { lagune: ["#1ec8a0", "#02090a", [0.02, 0.60, 0.46], [0.62, 1.0, 0.72], [1.0, 0.82, 0.24]], ozean: ["#2a78ff", "#020612", [0.06, 0.32, 1.0], [0.50, 0.88, 1.0], [0.30, 1.0, 0.86]], koralle: ["#ff6e46", "#0c0404", [1.0, 0.26, 0.12], [1.0, 0.74, 0.44], [1.0, 0.36, 0.72]], violett: ["#9b4bff", "#070313", [0.44, 0.16, 1.0], [0.90, 0.66, 1.0], [0.26, 0.94, 1.0]] };
  let N, S, FLIP, SHELL;
  // Rückenplatten: Mitte und Rippen (x nach vorn, y zur Seite)
  const PLATES = []; for (let i = 0; i < 5; i++) PLATES.push([92 - i * 46, 0, 27 - abs(i - 2) * 2.5, 25]); for (const sd of [-1, 1]) for (let i = 0; i < 4; i++) PLATES.push([69 - i * 46, sd * (50 + (i === 1 || i === 2 ? 7 : 0)), 26, 26 - (i === 3 ? 5 : 0)]); for (const sd of [-1, 1]) for (let i = 0; i < 7; i++) { const a = (i + 0.7) / 7.4 * PI; PLATES.push([cos(a) * 122, sd * sin(a) * 96, 15, 15]); }
  AW.run({
    colorMode: "rgb", props: { fontSize: 16, glow: 0.6, speed: 1, color: "lagune", size: 1, code: true },
    init(s) {
      N = AsciiNeon(s, TONES, { seed: 33, step: 7.4 }); if (!N.ok) return; const { R, W } = N, r = R.rnd;
      FLIP = N.quill((u) => 0.27 * Math.pow(sin(min(1, u * 0.88 + 0.12) * PI), 0.55), 0.052, 30, 10.5);
      const hex = (x, y) => { const q = PLATES.map((p) => { const dx = abs(x - p[0]) / p[2], dy = abs(y - p[1]) / p[3]; return max(dx * 0.88 + dy * 0.5, dy); }), b = Math.min(...q); return [q.indexOf(b), b]; };
      SHELL = PLATES.map((p, i) => { const f = R.shape((u, v) => { const x = p[0] + (u - 0.5) * 80, y = p[1] + v * 40; if (u > 1 || (x / 140) ** 2 + (y / 112) ** 2 > 1) return null; const [j, d] = hex(x, y); if (j !== i) return null; const edge = d > 0.86, l = 0.25 + 0.75 * max(0, 1 - d), up = 0.75 + 0.35 * (x / 140 - y / 160); return [...(edge ? mix(N.dark, N.light, 0.25).map((c) => c * 0.55) : mix(N.dark, N.light, l * 0.75).map((c) => c * (0.25 + 0.45 * l))).map((c) => c * up), edge ? atan2(y - p[1], x - p[0]) + PI / 2 : (x + y) * 0.02, 1, R.pick(edge ? "-~" : d < 0.35 ? "@#%" : "#*+=")]; }, 0.098); f.size = 11.2; return f; });
      S = { x: W * 0.4, y: 620, a: -0.5, v: 40, ph: 0, wave: -9, kids: [], blink: 3, sn: Array.from({ length: 60 }, () => [r() * W, r() * 1000, r(), r() * 7]) };
      // Lichtstrahlen von oben, Korallengrund
      for (let q = 0; q < 6; q++) { const x0 = W * (0.06 + q * 0.17 + r() * 0.05), w = 26 + r() * 50; for (let y = 0; y < 620; y += 15) for (let x = 0; x < w + y * 0.06; x += 13) if (r() < 0.5) R.still(x0 + x - y * 0.22, y, 10, 0.25, "|", ...mix(N.dark, N.light, 0.5), 0.13 * (1 - y / 640), 0, 0); }
      for (let i = 0; i < W / 26; i++) { const x0 = r() * W, g = r(), grow = (x, y, a, l, d) => { for (let j = 0; j < l / 8; j++) { x += cos(a) * 8; y += sin(a) * 8; a += (r() - 0.5) * 0.25; R.still(x, y, 13 - d * 2, a, "=#%"[(r() * 3) | 0], ...mix(g < 0.4 ? N.hot : N.dark, N.light, 0.25 + 0.2 * d), 0.24 + 0.14 * d, 2 + d * 2, 0.3); } if (d < 3) for (const q of [-1, 1]) grow(x, y, a + q * (0.3 + r() * 0.4), l * 0.62, d + 1); }; grow(x0, 1006, -PI / 2 + (r() - 0.5) * 0.4, 24 + r() * 42, 0); }
    },
    frame(s, t, dt) {
      if (!N.ok || !N.begin(t, dt)) return; dt = N.dt; const { R, W } = N, k = N.k * 1.2, r = R.rnd;
      const d = N.steer(S, N.goal[0], N.goal[1], 170 * (0.6 + 0.4 * k), 1.5, 140 * k); S.y = AW.clamp(S.y, 90, 900); S.x = AW.clamp(S.x, 0, W); S.ph += dt * (1.3 + S.v * 0.014); const beat = sin(S.ph * 1.6), pow = 0.5 + 0.5 * beat;
      for (const c of N.clicks) { S.wave = t; S.wx = c; N.ring(c[0], c[1], 220, N.light, 1.5, "~"); for (let i = 0; i < 3 && S.kids.length < 14; i++) { const a = r() * 6.3; S.kids.push({ x: S.x + cos(a) * 40, y: S.y + sin(a) * 40, a, v: 150, w: 0, ph: r() * 6, s: r() * 9, l: 16 + r() * 8 }); } }
      if (t > S.blink) S.blink = t + 3 + r() * 4; const ca = cos(S.a), sa = sin(S.a), H = (x, y) => [S.x + (x * ca - y * sa) * k, S.y + (x * sa + y * ca) * k], cap = (a, b, ra, rb, c, g, z, o) => R.cap(a, b, ra * k, rb * k, c, { k: g, z, ...o }), hd = AW.clamp(AsciiNeon.wrap(atan2(N.goal[1] - S.y, N.goal[0] - S.x) - S.a), -0.6, 0.6), skin = mix(N.dark, N.light, 0.35);
      // Flossen: vorn große Schwingen, hinten kleine Ruder
      for (const sd of [-1, 1]) { const a = S.a + sd * (1.05 + 0.62 * beat), l = (176 - 20 * pow) * k, o = H(82, sd * 78); R.patch(o, [cos(a) * l, sin(a) * l], [-sin(a) * l * (0.92 - pow * 0.25) * sd, cos(a) * l * (0.92 - pow * 0.25) * sd], 0.62, [1, 1, 1], FLIP); cap(H(66, sd * 62), [o[0] + cos(a) * 60 * k, o[1] + sin(a) * 60 * k], 24, 12, skin, 0.7, 0.60, { len: 74 * k }); const b = S.a + sd * (2.35 + 0.25 * sin(S.ph * 1.6 + 1.4)), l2 = 84 * k, o2 = H(-104, sd * 56); R.patch(o2, [cos(b) * l2, sin(b) * l2], [-sin(b) * l2, cos(b) * l2], 0.63, [0.9, 0.9, 0.9], FLIP); }
      cap(H(-134, 0), H(-168, sin(S.ph) * 8), 11, 3, skin, 0.7, 0.64, { len: 34 * k });
      // Hals und Kopf
      const ha = S.a + hd, n0 = H(120, 0), n1 = [n0[0] + cos(ha) * 46 * k, n0[1] + sin(ha) * 46 * k], h = (x, y) => [n1[0] + (x * cos(ha) - y * sin(ha)) * k, n1[1] + (x * sin(ha) + y * cos(ha)) * k]; cap(n0, n1, 25, 23, skin, 0.7, 0.60, { len: 46 * k }); cap(h(4, 0), h(34, 0), 29, 20, mix(N.dark, N.light, 0.5), 0.8, 0.55, { len: 30 * k }); cap(h(40, 0), h(52, 0), 13, 5, N.light, 0.8, 0.54, { len: 12 * k });
      for (const sd of [-1, 1]) { const e = h(26, sd * 19); R.cap(e, [e[0] + 0.4, e[1]], 7.5 * k, 7.5 * k, [0.02, 0.02, 0.03], { k: 0, z: 0.50, len: 1 }); if (S.blink - t > 0.14) R.free(e[0], e[1] - 2 * k, 11 * k + 2, 0, "@", 1, 1, 1, 1.3); }
      // Panzer: Rand, darüber die Platten; die Welle hebt sie nacheinander an
      cap(H(-28, 0), H(28, 0), 112, 112, N.dark.map((c) => c * 0.5), 0.3, 0.50, { len: 56 * k }); const wt = t - S.wave;
      PLATES.forEach((p, i) => { const e = wt < 3 ? Math.exp(-(((hypot(p[0] - 60, p[1]) / 95) - wt * 1.6) ** 2) * 9) : 0, br = 1.0 + 0.14 * sin(t * 1.2 + i * 1.7) + e * 1.7, q = 80 * k * (1 + e * 0.10), o = H(p[0] - 40 * (1 + e * 0.1), p[1]), c = e > 0.05 ? mix([1, 1, 1], N.hot, 0.35).map((v) => v * br) : [br, br, br]; R.patch(o, [ca * q, sa * q], [-sa * q * 0.5, ca * q * 0.5], 0.44 - e * 0.02, c, SHELL[i]); });
      // Nachwuchs schwimmt mit und verschwindet nach einer Weile in der Tiefe
      S.kids = S.kids.filter((q) => (q.l -= dt) > 0); S.kids.forEach((q, i) => { N.steer(q, S.x + cos(q.s + t * 0.3) * (170 + (i % 4) * 45) * k, S.y + sin(q.s + t * 0.3) * (150 + (i % 3) * 40) * k, 230, 3.2, 20); const fade = min(1, q.l / 2), c = cos(q.a), v = sin(q.a), K = 0.30 * k + 0.08, P = (x, y, sz, ch, col, al) => R.free(q.x + (x * c - y * v) * K, q.y + (x * v + y * c) * K, sz * (0.6 + K), q.a, ch, ...col, al * fade); for (let a = 0; a < 15; a++) { const w = a * 2.4, u = sqrt(a / 15) * 78; P(cos(w) * u, sin(w) * u * 0.8, 15, "#%*"[a % 3], mix(N.dark, N.light, 0.3 + 0.5 * (a % 3) / 2), 1); } const b2 = sin(t * 9 + q.ph) * 0.5; for (const sd of [-1, 1]) for (let j = 1; j <= 4; j++) { const a = sd * (1.0 + b2), l = 60 + j * 24; P(50 + cos(a) * l * 0.7, sin(a) * l + sd * 10, 14, "=", N.light, 0.9); } P(118, 0, 20, "@", N.light, 1.1); });
      S.sn.forEach((b) => { b[1] += (6 + b[2] * 14) * dt; b[0] += sin(t * 0.6 + b[3]) * 8 * dt; if (b[1] > 1010) { b[1] = -5; b[0] = r() * W; } R.free(b[0], b[1], 7 + b[2] * 8, 0, b[2] > 0.7 ? "*" : ".", ...N.light, 0.15 + b[2] * 0.4); }); if (r() < dt * (0.4 + pow)) N.sparks(...H(150, 0), 2, 30, N.light, 2, { ch: "oo.", g: -100, size: 12 });
      N.end([[S.x, S.y, 270 * k, 0.8], [N.goal[0], N.goal[1], 120, N.user ? 0.5 : 0]]);
    },
  });
})();
