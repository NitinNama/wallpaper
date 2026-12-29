// Neon-Wolf – schaut dir aus dem dunklen Wald entgegen und folgt der Maus mit Kopf und Augen. Klick: Er heult, der Mond wird heller, und ringsum leuchten die Augen seines Rudels auf.
(function () {
  "use strict";
  const AW = window.AsciiLive, { sin, cos, hypot, atan2, min, max, PI, abs } = Math, { lerp, mix, sm } = window.AsciiNeon;
  const TONES = { mond: ["#4a86ff", "#02050f", [0.10, 0.24, 0.92], [0.66, 0.86, 1.0], [1.0, 0.70, 0.10]], glut: ["#ff7828", "#0a0503", [0.96, 0.22, 0.04], [1.0, 0.76, 0.42], [0.36, 1.0, 0.72]], violett: ["#9646ff", "#070314", [0.42, 0.12, 1.0], [0.90, 0.66, 1.0], [0.24, 1.0, 0.92]], silber: ["#a0b4d2", "#05070b", [0.26, 0.34, 0.50], [0.94, 0.97, 1.0], [0.26, 0.76, 1.0]] };
  let N, S, FACE, MUZ, EAR, FUR, EYE;
  AW.run({
    colorMode: "rgb", props: { fontSize: 16, glow: 0.6, speed: 1, color: "mond", size: 1, code: true },
    init(s) {
      N = AsciiNeon(s, TONES, { seed: 63, step: 7.4, auto: () => [N.W / 2, 500] }); if (!N.ok) return; const { R, W, dark, light } = N, r = R.rnd, P = AsciiRig.poly, sym = (q) => [...q, ...q.slice(1, -1).reverse().map(([x, y]) => [-x, y])];
      const flow = (x, v) => atan2(v + 0.22, x * 1.2 + 1e-4), hair = (l, a, big) => [...mix(dark, light, l).map((c) => c * (0.16 + 0.95 * l)), a, big || 1, R.pick(l > 0.75 ? "#%=" : l > 0.4 ? "==~-" : "-~:")];
      // Gesicht: dunkle Stirn mit Mittelstreifen, helle Augenbrauen und Backen
      const H = P(sym([[0, -0.58], [0.20, -0.62], [0.40, -0.52], [0.56, -0.26], [0.70, 0.06], [0.74, 0.30], [0.58, 0.30], [0.54, 0.46], [0.38, 0.44], [0.26, 0.60], [0.15, 0.78], [0, 0.84]]));
      FACE = R.shape((u, v) => { const x = u - 0.8, q = abs(x); if (!H.in(x, v)) return null; const e = H.d(x, v), brow = Math.exp(-(((q - 0.25) / 0.12) ** 2) - ((v + 0.25 + q * 0.12) / 0.07) ** 2), cheek = sm((q - 0.26) / 0.22) * sm((v + 0.10) / 0.25), mask = Math.exp(-(((q - 0.24) / 0.17) ** 2) - ((v + 0.06) / 0.13) ** 2), mid = Math.exp(-((x / 0.055) ** 2)) * sm((0.1 - v) / 0.3), n = 0.5 + 0.5 * sin(q * 41 + v * 23) * sin(v * 37 - q * 12); let l = 0.20 + 0.16 * n + 0.75 * brow + 0.62 * cheek * (0.6 + 0.4 * n) - 0.3 * mask - 0.18 * mid; if (e < 0.05 && v > -0.4) l += 0.35; return hair(AW.clamp(l, 0.05, 1), flow(x, v), 1.05); }, 0.043); FACE.size = 11.5;
      const M = P(sym([[0, -0.52], [0.10, -0.50], [0.13, -0.10], [0.20, 0.18], [0.27, 0.36], [0.22, 0.52], [0.10, 0.60], [0, 0.61]])); MUZ = R.shape((u, v) => { const x = u - 0.8, q = abs(x); if (!M.in(x, v)) return null; const n = 0.5 + 0.5 * sin(q * 50 + v * 31), side = sm((q - 0.05) / 0.12) * sm((v + 0.05) / 0.3), line = q < 0.014 && v > 0.42, l = line ? 0.02 : 0.26 + 0.12 * n + 0.62 * side; return hair(AW.clamp(l, 0.03, 1), PI / 2 + (x > 0 ? -1 : 1) * (0.15 + side * 0.9), 1); }, 0.041); MUZ.size = 11.5;
      const A = P([[0.0, -0.44], [0.32, -0.42], [0.74, -0.22], [1.08, 0.02], [0.74, 0.26], [0.34, 0.42], [0.0, 0.40]]); EAR = R.shape((u, v) => { if (!A.in(u, v)) return null; const e = A.d(u, v), n = 0.5 + 0.5 * sin(v * 40 + u * 9); if (e < 0.10) return hair(0.72 + 0.28 * n, v > 0 ? -0.3 : 0.3, 1); return [...mix(N.hot, dark, 0.35 + 0.4 * n).map((c) => c * (0.22 + 0.5 * n)), 0.05, 1, R.pick("-~=")]; }, 0.066); EAR.size = 11;
      FUR = N.quill((u) => 0.20 * Math.pow(sin(min(1, u * 0.9 + 0.10) * PI), 0.7) * (1.1 - u * 0.5), 0.075, 24, 10.8);
      const Y = P([[0.0, 0.10], [0.36, -0.30], [0.80, -0.40], [1.30, -0.22], [1.60, -0.10], [1.24, 0.24], [0.76, 0.34], [0.34, 0.26]]); EYE = R.shape((u, v) => { if (!Y.in(u, v)) return null; const x = u - 0.82, d = hypot(x, v * 1.25), e = Y.d(u, v), a = atan2(v, x), l = abs(sin(a * 9 + d * 4)); if (e < 0.055) return [0.01, 0.01, 0.02, 0, 1.1, R.idx["#"]]; return [...mix(N.hot, [1, 1, 0.85], 0.25 + 0.4 * l).map((c) => c * (0.55 + 0.65 * l)), a, 1, R.pick("=#%")]; }, 0.12); EYE.size = 10;
      S = { hx: 0, hy: 0, ex: 0, ey: 0, howl: -9, blink: 3, tw: 0, twT: 2, twS: 1, moon: N.disc(W < 800 ? 190 : 250), pack: [], X: W * (W > 1250 ? 0.54 : 0.5) };
      const px = W * (W < 800 ? 0.74 : 0.80); S.mx = px; S.my = W < 800 ? 180 : 250; N.stars(170, 620, (x, y) => hypot(x - S.mx, y - S.my) < S.moon.r + 12);
      // Nadelwald: hinten blass, vorn dunkel mit hellen Kanten
      for (const [n, base, h, a] of [[W / 34, 760, 300, 0.20], [W / 52, 900, 460, 0.34]]) for (let i = 0; i < n; i++) { const x = (i + r() * 0.9) * W / n, H2 = h * (0.55 + r() * 0.6), g = r(); if (a > 0.3 && abs(x - S.X) < 210 * N.k) continue; for (let y = 0; y < H2; y += 12) { const w = (y / H2) * H2 * 0.20 * (0.72 + 0.28 * ((y / 40) % 1)); for (let q = -w; q <= w; q += 11) if (r() < 0.62) R.still(x + q + (r() - 0.5) * 5, base - H2 + y, 11, q < 0 ? -0.5 : 0.5, q < 0 ? "/" : "\\", ...mix(dark, light, abs(q) > w - 13 ? 0.45 : g * 0.15), a * (0.35 + 0.65 * r()) * (abs(q) > w - 13 ? 1.1 : 0.6), 3 * (1 - y / H2), a > 0.3 ? 0.35 : 0.6); } }
      for (let i = 0; i < 9; i++) { const sd = i & 1 ? 1 : -1; S.pack.push([S.X + sd * (270 + r() * max(60, W / 2 - 300)) * (W < 800 ? 0.62 : 1), 560 + r() * 330, 0.55 + r() * 0.6, r() * 1.6, r() * 9]); }
    },
    frame(s, t, dt) {
      if (!N.ok || !N.begin(t, dt)) return; dt = N.dt; const { R, W, dark, light } = N, r = R.rnd, k = N.k * 1.12, HR = 300 * k;
      if (N.clicks.length && t - S.howl > 1) { S.howl = t; S.rn = 0; } const ht = t - S.howl, howl = sm(ht / 0.35) * (1 - sm((ht - 2.1) / 0.6));
      if (howl > 0.5 && ht > S.rn) { S.rn = ht + 0.28; S.ringNow = 1; }
      const X = S.X, Y = 520 - (N.tall ? 40 : 0), g = N.goal, tx = AW.clamp((g[0] - X) / 480, -1, 1), ty = AW.clamp((g[1] - Y) / 420, -1, 1); S.ex = lerp(S.ex, tx, min(1, dt * 8)); S.ey = lerp(S.ey, ty, min(1, dt * 8)); S.hx = lerp(S.hx, tx * (1 - howl * 0.6), min(1, dt * 2.8)); S.hy = lerp(S.hy, howl > 0.02 ? lerp(ty, -1.25, howl) : ty, min(1, dt * (howl ? 6 : 2.8)));
      if (t > S.blink) S.blink = t + 2.4 + r() * 5; const blink = max(S.blink - t < 0.13 ? 1 : 0, howl * 0.72); if (t > S.twT) { S.twT = t + 1.5 + r() * 4; S.tw = 1; S.twS = r() < 0.5 ? -1 : 1; } S.tw = max(0, S.tw - dt * 3);
      N.moon(S.moon, S.mx, S.my, mix(light, [1, 1, 0.95], 0.4), 0.72 + howl * 0.8);
      // Rudel: Augenpaare zwischen den Bäumen
      for (const q of S.pack) { const a = sm((ht - 1.1 - q[3]) / 0.5) * (1 - sm((ht - 6 - q[3]) / 2)), b = sin(t * 0.7 + q[4]) > 0.97 ? 0.1 : 1; if (a > 0.01) for (const sd of [-1, 1]) { R.back(q[0] + sd * 13 * q[2], q[1], 15 * q[2], sd * 0.3, "@", ...N.hot, a * b); R.back(q[0] + sd * 13 * q[2], q[1], 60 * q[2], 0, R.soft, ...N.hot, a * b * 0.8); } }

      const br = sin(t * 1.5) * 4 * k, cx = X + S.hx * 26 * k, cy = Y + S.hy * 20 * k + br, sx = 1 - 0.10 * abs(S.hx), tilt = S.hx * 0.10, ca = cos(tilt), sa = sin(tilt), Q = (x, y) => [cx + (x * sx * ca - y * sa) * HR, cy + (x * sx * sa + y * ca) * HR];
      const patch = (form, x, y, q, z, c) => R.patch([cx + ((x - 0.8 * q) * sx * ca - y * sa) * HR, cy + ((x - 0.8 * q) * sx * sa + y * ca) * HR], [ca * sx * HR * q, sa * sx * HR * q], [-sa * HR * q, ca * HR * q], z, c, form);
      // Brust und Mähne: Fellreihen, die im Wind wehen
      for (let j = 0; j < 8; j++) { const v = j / 7, n = 11, w = lerp(330, 205, v) * k, y = Y + lerp(560, 150, v) * k + br * 0.5; for (let i = 0; i < n; i++) { const q = (i + (j & 1) * 0.5) / (n - 0.5) * 2 - 1, a = PI / 2 - q * (0.55 + v * 0.35) + sin(t * 1.3 + j * 0.9 + i * 0.5) * 0.07, l = (190 - abs(q) * 20) * k, c = (0.42 + 0.55 * v) * (1 - 0.35 * abs(q)) + (abs(q) < 0.35 ? 0.35 : 0); R.patch([X + q * w + S.hx * 10 * v * k, y - 70 * k + q * q * 40 * k], [cos(a) * l, sin(a) * l], [-sin(a) * l * 0.95, cos(a) * l * 0.95], 0.72 - j * 0.004, [c, c, c], FUR); } }
      for (let i = 0; i < 22; i++) { const u = (i / 21 * 2 - 1), a = PI / 2 - u * 2.35, o = Q(cos(a) * 0.44 * (u ? 1 : 1), sin(a) * 0.36 - 0.02), l = HR * (0.56 + 0.10 * sin(i * 2.4)) * (abs(u) > 0.86 ? 0.75 : 1), w = a + sin(t * 1.6 + i) * 0.05, c = 0.62 + 0.38 * abs(u); R.patch(o, [cos(w) * l, sin(w) * l], [-sin(w) * l * 0.9, cos(w) * l * 0.9], 0.60 + (i & 1) * 0.004, [c, c, c], FUR); }
      // Ohren zucken einzeln, beim Heulen legt er sie an
      for (const sd of [-1, 1]) { const o = Q(sd * 0.40, -0.40), a = -PI / 2 + sd * (0.20 + howl * 0.75 + (S.twS === sd ? S.tw * sin(t * 40) * 0.12 : 0)) + tilt, l = HR * 0.60 * (1 - howl * 0.2), w = l * (0.86 + sd * S.hx * 0.22); R.patch(o, [cos(a) * l, sin(a) * l], [-sin(a) * w * sd, cos(a) * w * sd], 0.54, [1, 1, 1], EAR); }
      const L = 1 + howl * 0.25; patch(FACE, 0, 0, 1, 0.46, [L, L, L]);
      // Augen: Mandeln mit senkrecht wacher Pupille
      for (const sd of [-1, 1]) { const e = Q(sd * 0.245 + S.hx * 0.035, -0.055 + S.hy * 0.03), q = HR * 0.125 * (1 + sd * S.hx * 0.10), op = max(0.07, 1 - blink), a = tilt - sd * 0.20, c = cos(a) * sd, v = sin(a) * sd; R.patch([e[0] - c * q * 0.82, e[1] - v * q * 0.82], [c * q, v * q], [-sin(a) * q * op * 2.1, cos(a) * q * op * 2.1], 0.40, [0.95, 0.95, 0.95], EYE); const p = [e[0] + S.ex * 9 * k, e[1] + S.ey * 5 * k]; R.cap(p, [p[0] + 0.4, p[1]], 12.5 * k, 12.5 * k, [0.02, 0.02, 0.03], { k: 0, z: 0.38, len: 1, a: op > 0.5 ? 1 : 0 }); if (op > 0.5) { R.free(p[0] - 5 * k, p[1] - 5 * k, 14 * k + 2, 0, "@", 1, 1, 1, 1.3); R.free(e[0], e[1], 130 * k, 0, R.soft, ...N.hot, 0.22 + howl * 0.7); } }
      // Schnauze liegt näher und wandert deshalb weiter mit
      const mx = S.hx * 0.10, my = 0.16 + S.hy * 0.07; patch(MUZ, mx, my, 0.94, 0.34, [1.05, 1.05, 1.05]); const nq = Q(mx * 1.25, my + 0.42), jaw = howl * 0.13;
      if (howl > 0.02) { const o = Q(mx * 1.1, my + 0.60 + jaw * 0.4); R.cap(o, [o[0], o[1] + 1], (34 + 14 * howl) * k, (30 + 20 * howl) * k, [0.03, 0.02, 0.04], { k: 0, z: 0.36, len: 1 }); } else R.cap([-900, 0], [-900, 1], 34 * k, 30 * k, [0, 0, 0], { k: 0, z: 0.36, len: 1 });
      for (const sd of [-1, 1]) { const o = howl > 0.02 ? Q(mx * 1.2 + sd * 0.055, my + 0.555) : [-900, 0], e = [o[0], o[1] + (4 + howl * 26) * k]; R.cap(o, e, 7 * k * max(0.01, howl), 1.5 * k * max(0.01, howl), [1, 1, 1], { k: 0.7, z: 0.33, len: 26 * k }); }
      R.cap([nq[0] - 17 * k, nq[1]], [nq[0] + 17 * k, nq[1]], 21 * k, 21 * k, [0.10, 0.12, 0.20], { k: 1, z: 0.28, len: 34 * k }); R.free(nq[0] - 9 * k, nq[1] - 9 * k, 20 * k, 0, "=", ...light, 1.1);
      if (S.ringNow) { S.ringNow = 0; N.ring(nq[0], nq[1] + 50 * k, 620, light, 2.2); N.sparks(nq[0], nq[1] + 40 * k, 10, 220, light, 1.6, { a: -PI / 2, spread: 1.6, g: -30 }); }
      // Atem in der Kälte, treibender Schnee
      if (howl < 0.1 && sin(t * 1.5) > 0.6 && r() < dt * 26) N.sparks(nq[0] + (r() - 0.5) * 30 * k, nq[1] + 26 * k, 1, 46, light, 1.8, { a: PI / 2 + S.hx * -0.6, spread: 1.3, ch: "~.:", g: -46, size: 13 });
      for (let i = 0; i < 60; i++) { const h = (i * 0.618) % 1, y = ((i * 97 + t * (22 + h * 34)) % 1040) - 20, x = ((i * 173 + t * (10 + h * 24) + sin(t * 0.8 + i) * 22) % (W + 40) + W + 40) % (W + 40) - 20; R.free(x, y, 8 + h * 9, 0, h > 0.6 ? "*" : ".", ...light, 0.18 + h * 0.42); }
      N.end([[X, Y, 330 * k, 0.5 + howl * 0.5], [N.goal[0], N.goal[1], 130, N.user ? 0.6 : 0]]);
    },
  });
})();
