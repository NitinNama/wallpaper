// Datenquellen für „Mein Desktop“ und die Musik-Wallpaper: Systemdaten, Systemton, laufender Titel. Nur gelesen, nur bei Bedarf.
"use strict";
const fs = require("fs"), os = require("os"), { spawn, execFile } = require("child_process"), { log, clean } = require("./env");

// ------------------------------------------------------------------ CPU, RAM, Platte, Akku
let last = null;
function system() {
  const num = (f) => { try { return +fs.readFileSync(f, "utf8"); } catch { return NaN; } }, r = (v, n) => +v.toFixed(n);
  let cpu = 0;
  try { const c = fs.readFileSync("/proc/stat", "utf8").split("\n")[0].trim().split(/\s+/).slice(1, 9).map(Number), idle = c[3] + c[4], total = c.reduce((a, b) => a + b, 0); if (last && total > last.total) cpu = 1 - (idle - last.idle) / (total - last.total); last = { idle, total }; } catch { /* kein /proc */ }
  let free = os.freemem(); try { free = +/MemAvailable:\s+(\d+)/.exec(fs.readFileSync("/proc/meminfo", "utf8"))[1] * 1024; } catch { /* älterer Kernel */ }
  const total = os.totalmem(), out = { type: "system", cpu: r(Math.max(0, Math.min(1, cpu)), 3), ram: r((total - free) / total, 3), ramUsed: r((total - free) / 2 ** 30, 1), ramTotal: r(total / 2 ** 30, 1), disk: null, diskFree: null, battery: null, charging: false };
  try { const d = fs.statfsSync(os.homedir()); out.disk = r(1 - d.bavail / d.blocks, 3); out.diskFree = Math.round((d.bavail * d.bsize) / 2 ** 30); } catch { /* nicht lesbar */ }
  try {
    for (const n of fs.readdirSync("/sys/class/power_supply")) {
      const p = "/sys/class/power_supply/" + n + "/", cap = num(p + "capacity");
      if (fs.readFileSync(p + "type", "utf8").trim() !== "Battery" || !(cap >= 0) || (fs.existsSync(p + "scope") && fs.readFileSync(p + "scope", "utf8").trim() === "Device")) continue;
      out.battery = r(cap / 100, 2); out.charging = fs.readFileSync(p + "status", "utf8").trim() !== "Discharging"; break;
    }
  } catch { /* kein Akku */ }
  return out;
}

// ------------------------------------------------------------------ Systemton (Mitschnitt der Ausgabe, kein Mikrofon)
const BANDS = 48, N = 2048, RATE = 48000;
const audio = { proc: null, ring: new Float32Array(N), pos: 0, fresh: false, bands: new Float32Array(BANDS), gain: 1, wait: 0 };
const hann = Float32Array.from({ length: N }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (N - 1)));
const RECORDERS = [
  ["parec", ["--device=@DEFAULT_MONITOR@", "--format=float32le", "--rate=" + RATE, "--channels=1", "--latency-msec=30", "--client-name=AsciiLive"]],
  ["pw-record", ["-P", "{ stream.capture.sink=true node.name=AsciiLive }", "--format=f32", "--rate=" + RATE, "--channels=1", "--latency=30ms", "-"]],
];
function audioStart(k = 0) {
  if (audio.proc || k >= RECORDERS.length || Date.now() < audio.wait) return;
  const [cmd, args] = RECORDERS[k], p = (audio.proc = spawn(cmd, args, { env: clean(), stdio: ["ignore", "pipe", "ignore"] })), t0 = Date.now();
  let rest = Buffer.alloc(0);
  p.stdout.on("data", (b) => {
    b = rest.length ? Buffer.concat([rest, b]) : b; const n = b.length >> 2; rest = b.subarray(n * 4);
    for (let i = 0; i < n; i++) { audio.ring[audio.pos] = b.readFloatLE(i * 4); audio.pos = (audio.pos + 1) % N; }
    if (n) audio.fresh = true;
  });
  const gone = () => { if (audio.proc !== p) return; audio.proc = null; if (Date.now() - t0 < 1500) { if (k + 1 < RECORDERS.length) audioStart(k + 1); else { audio.wait = Date.now() + 30000; log("Kein Mitschnitt des Systemtons möglich (parec oder pw-record fehlt)"); } } };
  p.on("error", gone); p.on("exit", gone);
}
function audioStop() { const p = audio.proc; audio.proc = null; if (p) p.kill(); audio.bands.fill(0); }
function fft(re, im) {
  for (let i = 1, j = 0; i < N; i++) { let bit = N >> 1; for (; j & bit; bit >>= 1) j ^= bit; j ^= bit; if (i < j) { let t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t; } }
  for (let len = 2; len <= N; len <<= 1) {
    const a = (-2 * Math.PI) / len, wr = Math.cos(a), wi = Math.sin(a), h = len >> 1;
    for (let i = 0; i < N; i += len) for (let k = 0, cr = 1, ci = 0; k < h; k++) {
      const p = i + k, q = p + h, xr = re[q] * cr - im[q] * ci, xi = re[q] * ci + im[q] * cr;
      re[q] = re[p] - xr; im[q] = im[p] - xi; re[p] += xr; im[p] += xi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t;
    }
  }
}
/** 48 logarithmisch verteilte Bänder, 0..1, mit automatischer Lautstärke (wie AudioSpectrum.cs) */
function audioBands() {
  const B = audio.bands;
  if (!audio.fresh) for (let b = 0; b < BANDS; b++) B[b] *= 0.9;
  else {
    audio.fresh = false;
    const re = new Float32Array(N), im = new Float32Array(N), raw = new Float32Array(BANDS); let max = 0;
    for (let i = 0; i < N; i++) re[i] = audio.ring[(audio.pos + i) % N] * hann[i];
    fft(re, im);
    for (let b = 0; b < BANDS; b++) {
      const f = (k) => ((40 * Math.pow(400, k / BANDS)) * N) / RATE, i0 = Math.max(1, Math.floor(f(b))), i1 = Math.min(N / 2 - 1, Math.max(i0 + 1, Math.floor(f(b + 1)))); let acc = 0;
      for (let i = i0; i < i1; i++) acc = Math.max(acc, Math.hypot(re[i], im[i]) / N);
      raw[b] = Math.max(0, (Math.log10(acc * (1 + b * 0.08) + 1e-6) + 4.5) / 4); max = Math.max(max, raw[b]);
    }
    audio.gain = Math.max(0.3, max > 0.05 ? Math.max(audio.gain * 0.995, max) : audio.gain * 0.995);
    for (let b = 0; b < BANDS; b++) { const v = Math.min(1, raw[b] / audio.gain); B[b] = v > B[b] ? v : B[b] * 0.85 + v * 0.15; }
  }
  return Array.from(B, (v) => Math.round(v * 1000) / 1000);
}

// ------------------------------------------------------------------ Laufender Titel (MPRIS über busctl)
const bus = (...a) => new Promise((ok) => execFile("busctl", ["--user", "--json=short", ...a], { env: clean(), timeout: 1500, maxBuffer: 1 << 20 }, (e, out) => { if (e) return ok(null); try { ok(JSON.parse(out)); } catch { ok(null); } }));
let art = { key: "", data: null };
async function media() {
  const none = { type: "media", title: "" }, list = await bus("list"); if (!Array.isArray(list)) return none;
  const all = [];
  for (const { name } of list) {
    if (!name || !name.startsWith("org.mpris.MediaPlayer2.")) continue;
    const r = await bus("call", name, "/org/mpris/MediaPlayer2", "org.freedesktop.DBus.Properties", "GetAll", "s", "org.mpris.MediaPlayer2.Player"), p = r && r.data && r.data[0];
    if (p) all.push([name, p]);
  }
  const val = (v) => (v && typeof v === "object" && "data" in v ? v.data : v), playing = ([, p]) => val(p.PlaybackStatus) === "Playing", hit = all.find(playing) || all[0]; if (!hit) return none;
  const m = val(hit[1].Metadata) || {}, title = String(val(m["xesam:title"]) || "").trim(); if (!title) return none;
  const pos = await bus("get-property", hit[0], "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", "Position"), dur = (+val(m["mpris:length"]) || 0) / 1e6;
  const artist = [].concat(val(m["xesam:artist"]) || val(m["xesam:albumArtist"]) || "").join(", "), album = String(val(m["xesam:album"]) || ""), key = title + "|" + artist + "|" + album;
  if (key !== art.key) art = { key, data: cover(String(val(m["mpris:artUrl"]) || "")) };
  let at = (+val(pos) || 0) / 1e6; if (dur > 0) at = Math.min(at, dur);
  return { type: "media", title, artist, album, playing: playing(hit), pos: Math.round(at * 10) / 10, dur: Math.round(dur * 10) / 10, art: art.data };
}
/** Albumbild auf 24x24 verkleinert (RGB, Base64). Nur lokale Bilder: Für Bilder aus dem Netz fragt AsciiLive niemanden. */
function cover(url) {
  try {
    const { nativeImage } = require("electron"), { fileURLToPath } = require("url");
    const img = url.startsWith("file://") ? nativeImage.createFromPath(fileURLToPath(url)) : url.startsWith("data:image/") ? nativeImage.createFromDataURL(url) : null; if (!img || img.isEmpty()) return null;
    const s = img.getSize(), side = Math.min(s.width, s.height), px = img.crop({ x: (s.width - side) >> 1, y: (s.height - side) >> 1, width: side, height: side }).resize({ width: 24, height: 24, quality: "best" }).toBitmap(), rgb = Buffer.alloc(1728);
    for (let i = 0; i < 576; i++) { rgb[i * 3] = px[i * 4 + 2]; rgb[i * 3 + 1] = px[i * 4 + 1]; rgb[i * 3 + 2] = px[i * 4]; }
    return rgb.toString("base64");
  } catch { return null; }
}

module.exports = { system, media, audioStart, audioStop, audioBands, audioRunning: () => !!audio.proc };
