// Neon-Krake – acht Arme mit eigenem Willen: Sie tasten nach deiner Maus. Klick: Die Krake stößt eine Tintenwolke aus, schießt davon und wechselt die Farbe.
(function () {
  "use strict";
  const AW = window.AsciiLive, { sin, cos, hypot, atan2, min, max, PI, abs, exp } = Math, { lerp, mix, sm, wrap } = window.AsciiNeon;
  const TONES = { koralle: ["#ff5a46", "#0b0306", [1.0, 0.20, 0.16], [1.0, 0.66, 0.42], [1.0, 0.30, 0.76]], tiefsee: ["#2a6eff", "#02050f", [0.08, 0.28, 1.0], [0.46, 0.86, 1.0], [0.62, 0.30, 1.0]], gift: ["#3cdc5a", "#020a05", [0.04, 0.68, 0.26], [0.78, 1.0, 0.46], [0.16, 0.90, 1.0]], violett: ["#aa46ff", "#080313", [0.54, 0.14, 1.0], [0.96, 0.62, 1.0], [1.0, 0.36, 0.56]] };
  const ARMS = 8, SEG = 17; let N, S;
  AW.run({
    colorMode: "rgb", props: { fontSize: 16, glow: 0.6, speed: 1, color: "koralle", size: 1, code: true },
    init(s) {
      N = AsciiNeon(s, TONES, { seed: 44, step: 7.4, wander: (t) => [N.W * (0.5 + 0.30 * sin(t * 0.17)), 430 + 200 * sin(t * 0.27)] }); if (!N.ok) return; const { R, W } = N, r = R.rnd;
      S = { x: W / 2, y: 380, vx: 0, vy: 0, tilt: 0, arms: Array.from({ length: ARMS }, (_, i) => Array.from({ length: SEG }, (_, j) => [W / 2 + (i - 3.5) * (10 + j * 6), 440 + j * 24])), ink: [], hue: 0, hueT: 0, puff: 0, blink: 3, breath: 0, sn: Array.from({ length: 70 }, () => [r() * W, r() * 1000, r(), r() * 7]) };
      for (let i = 0; i < W / 8; i++) { const x = r() * W, y = 955 + r() * 50 - 18 * sin(x * 0.012); R.still(x, y, 10 + r() * 7, 0, ".:o*"[(r() * 4) | 0], ...mix(N.dark, N.light, r() * 0.8), 0.12 + r() * 0.34, 0, 0.3); }
      for (let q = 0; q < W / 170; q++) { const x0 = r() * W, h = 90 + r() * 190; for (let j = -2; j <= 2; j++) for (let y = 0; y < h * (1 - abs(j) * 0.16); y += 9) R.still(x0 + j * 16 + sin(y * 0.03 + j) * 9, 990 - y, 12, sin(y * 0.03 + j) * 0.5, "()|"[(y / 9 + j + 9 | 0) % 3], ...mix(N.dark, N.hot, 0.5), 0.10 + 0.22 * y / h, y / h * 12, 0.3); }
    },
    frame(s, t, dt) {
      if (!N.ok || !N.begin(t, dt)) return; dt = N.dt; const { R, W, k } = N, r = R.rnd, g = N.goal;
      for (const c of N.clicks) { const a = atan2(S.y - c[1], S.x - c[0]) + (r() - 0.5) * 0.5; S.vx += cos(a) * 860; S.vy += sin(a) * 700 - 80; S.puff = 1; S.hueT = 1 - S.hueT; for (let i = 0; i < 130; i++) { const b = a + PI + (r() - 0.5) * 1.7, v = 60 + r() * 360; S.ink.push([S.x + (r() - 0.5) * 60, S.y + 60 * k, cos(b) * v, sin(b) * v, 0, 3 + r() * 4, r()]); } N.ring(c[0], c[1], 130, N.hot, 1); }
      S.hue = lerp(S.hue, S.hueT, min(1, dt * 1.7)); S.puff = max(0, S.puff - dt * 0.8); S.breath += dt * (1.5 + S.puff * 5); const dx = g[0] - S.x, dy = g[1] - 150 * k - S.y, d = hypot(dx, dy) || 1, pull = AW.clamp((d - 110 * k) * 0.9, 0, 260), jet = max(0, sin(S.breath * 1.3)) ** 2; S.vx += (dx / d * pull * (0.5 + jet * 1.4) - S.vx * 1.25) * dt; S.vy += (dy / d * pull * (0.5 + jet * 1.4) - S.vy * 1.25) * dt; S.x = AW.clamp(S.x + S.vx * dt, 60 * k, W - 60 * k); S.y = AW.clamp(S.y + S.vy * dt, 190 * k, 760); S.tilt = lerp(S.tilt, AW.clamp(S.vx * 0.0014, -0.6, 0.6), min(1, dt * 4));
      const ca = cos(S.tilt), sa = sin(S.tilt), H = (x, y) => [S.x + (x * ca - y * sa) * k, S.y + (x * sa + y * ca) * k], cap = (a, b, ra, rb, c, q, z, o) => R.cap(a, b, ra * k, rb * k, c, { k: q, z, ...o }), dark = mix(N.dark, N.hot, S.hue), light = mix(N.light, mix(N.hot, [1, 1, 1], 0.45), S.hue), tone = (u) => mix(dark, light, u);
      // Arme: zwei greifen nach der Maus, die anderen treiben. Danach zieht jedes Glied das nächste
      const L = (n) => 25 * k * (1 - n * 0.018), near = [...Array(ARMS).keys()].sort((a, b) => abs((a - 3.5) * 40 * k - dx) - abs((b - 3.5) * 40 * k - dx)).slice(0, 2);
      S.arms.forEach((A, i) => {
        const q = (i - 3.5) / 3.5, root = H(q * 62, 40 + (1 - q * q) * 20), reach = near.includes(i) && N.user ? 1 : 0; A[0][0] = root[0]; A[0][1] = root[1];
        for (let j = 1; j < SEG; j++) { const u = j / (SEG - 1), p = A[j], a = PI / 2 - q * (0.95 - jet * 0.45) + S.tilt + sin(t * 1.1 + i * 1.9 - j * 0.42) * (0.25 + u * 1.15), tx = A[j - 1][0] + cos(a) * L(j), ty = A[j - 1][1] + sin(a) * L(j), f = min(1, dt * (5.5 - u * 3.4)); p[0] += (tx - p[0]) * f; p[1] += (ty - p[1]) * f; if (reach) { const e = u * u * min(1, dt * 7), X = g[0] - p[0], Y = g[1] - p[1], D = hypot(X, Y) || 1, F = min(D, 95) * e; p[0] += X / D * F + sin(t * 6 + j) * 1.2; p[1] += Y / D * F; } }
        N.drag(A, A.map((_, j) => L(j))); const back = i % 2, z = back ? 0.60 : 0.44, w = (j) => (24 * (1 - j / SEG) ** 0.8 + 3.2);
        for (let j = 0; j < SEG - 1; j++) { cap(A[j], A[j + 1], w(j), w(j + 1), tone((back ? 0.0 : 0.10) + 0.34 * j / SEG + 0.10 * (j & 1)).map((c) => c * (back ? 0.55 : 0.8)), 0.55, z + j * 0.001, { len: 24 * k }); if (j % 2 === 0 && j < 14) { const nx = A[j + 1][1] - A[j][1], ny = A[j][0] - A[j + 1][0], l = hypot(nx, ny) || 1, sd = q < 0 ? -1 : 1, e = w(j) * 0.55 * k; R.free(A[j][0] + nx / l * e * sd, A[j][1] + ny / l * e * sd, (15 - j * 0.6) * k + 3, 0, "o", ...light, back ? 0.35 : 0.85); } } if (reach) { const e = A[SEG - 1]; R.free(e[0], e[1], 42 * k, 0, R.soft, ...light, 1); }
      });
      // Mantel: großer Sack, atmet; Flecken wechseln die Farbe
      const br = 1 + 0.05 * sin(S.breath * 1.3) - S.puff * 0.14, sag = S.tilt * -46; cap(H(sag * 1.2, -118 / br), H(sag * 0.3, -34), 88 * br, 66, tone(0.10).map((c) => c * 0.8), 0.55, 0.40, { len: 84 * k }); cap(H(-36, 16), H(36, 16), 42, 42, tone(0.18).map((c) => c * 0.85), 0.5, 0.38, { len: 72 * k });
      for (let i = 0; i < 11; i++) { const a = i * 2.4, u = Math.sqrt((i + 0.6) / 11), p = H(sag * (0.9 - u * 0.2) + cos(a) * u * 66 * br, -104 + sin(a) * u * 62), q = 5 + (i % 3) * 3.4; R.cap(p, [p[0] + 0.4, p[1]], q * k, q * k, mix(light, N.hot, 0.3 + 0.6 * abs(sin(t * 0.8 + i))), { k: 0.9, z: 0.34, len: 1 }); }
      if (t > S.blink) S.blink = t + 2.5 + r() * 4; for (const sd of [-1, 1]) { const e = H(sd * 47, 0); N.eye(e[0], e[1], 21 * k, 0, 0, 0.30, mix([1, 1, 0.9], light, 0.35), S.blink - t < 0.14); }
      // Tinte: dunkle Schwaden, die langsam zerfließen
      S.ink = S.ink.filter((b) => (b[4] += dt) < b[5]).slice(-420); for (const b of S.ink) { const e = exp(-dt * 1.5); b[2] = b[2] * e + sin(t + b[6] * 40) * 14 * dt; b[3] = b[3] * e - 5 * dt; b[0] += b[2] * dt; b[1] += b[3] * dt; const a = b[4] / b[5]; R.free(b[0], b[1], 13 + a * 26, b[6] * 6 + a * 2, "&%@#8"[(b[6] * 5) | 0], ...mix(N.hot, [0.25, 0.12, 0.45], a), (1 - a) ** 1.4 * 0.75); }
      S.sn.forEach((b) => { b[1] += (7 + b[2] * 16) * dt; b[0] += sin(t * 0.5 + b[3]) * 9 * dt; if (b[1] > 1010) { b[1] = -5; b[0] = r() * W; } R.free(b[0], b[1], 7 + b[2] * 7, 0, b[2] > 0.75 ? "*" : ".", ...N.light, 0.14 + b[2] * 0.38); });
      N.end([[S.x, S.y - 40 * k, 280 * k, 0.75], [g[0], g[1], 130, N.user ? 0.6 : 0]]);
    },
  });
})();
