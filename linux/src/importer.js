// Eigene Fotos und Videos als Wallpaper. Umgerechnet wird live im Wallpaper; hier entsteht nur ein Ordner mit einer Kopie.
"use strict";
const fs = require("fs"), path = require("path"), os = require("os"), { spawn, spawnSync } = require("child_process"), { nativeImage } = require("electron"), { dirs, clean } = require("./env"), { parse } = require("./library");

const PHOTO = ["jpg", "jpeg", "png", "bmp", "webp"], PLAYABLE = ["mp4", "m4v", "mov", "webm", "mkv", "ogv"], ANIMATED = ["gif", "webp"], VIDEO = [...PLAYABLE, ...ANIMATED, "avi", "wmv", "mpg", "mpeg", "m2ts", "mts", "ts", "3gp"];
const extOf = (f) => path.extname(f).slice(1).toLowerCase(), isVideo = (f) => VIDEO.includes(extOf(f));
const slug = (x, d) => x.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-+|-+$/g, "").slice(0, 40) || d, pretty = (x, d) => x.replace(/[_-]/g, " ").trim() || d;

function folder(kind, file) {
  const base = path.parse(file).name; let dir = path.join(dirs.user, kind + "-" + slug(base, "bild")); const first = dir;
  for (let n = 2; fs.existsSync(dir); n++) dir = first + "-" + n;
  fs.mkdirSync(dir, { recursive: true }); return { dir, base };
}
function manifest(dir, template, name) {
  const m = parse(fs.readFileSync(path.join(dirs.builtin, "_shared", template), "utf8")); delete m._info; m.name = name; m.author = os.userInfo().username;
  fs.writeFileSync(path.join(dir, "wallpaper.json"), JSON.stringify(m, null, 2));
}

function photo(file) {
  let img = nativeImage.createFromPath(file); if (img.isEmpty()) throw new Error("?");
  const turn = orientation(file), { width: w, height: h } = img.getSize(), k = Math.min(1, 1600 / Math.max(w, h)); if (k < 1) img = img.resize({ width: Math.round(w * k), height: Math.round(h * k), quality: "best" });
  if (turn > 1) img = rotate(img, turn);
  const { dir, base } = folder("foto", file);
  try {
    fs.writeFileSync(path.join(dir, "photo.jpg"), img.toJPEG(88)); manifest(dir, "photo-template.json", pretty(base, "Mein Foto"));
    fs.writeFileSync(path.join(dir, "index.html"), '<!doctype html>\n<html lang="de">\n<head>\n  <meta charset="utf-8">\n  <title>Foto</title>\n</head>\n<body>\n  <script src="../_shared/ascii.js"></script>\n  <script src="../_shared/photo.js"></script>\n  <script src="main.js"></script>\n</body>\n</html>\n');
    fs.writeFileSync(path.join(dir, "main.js"), '// Importiertes Foto. Effekte lassen sich in der Galerie einstellen oder hier genauer festlegen,\n// z. B. effects: [{ type: "water", rect: [0, 0.7, 1, 1] }], siehe _shared/photo.js.\nAsciiPhoto({ image: "photo.jpg", effects: [] });\n');
  } catch (e) { fs.rmSync(dir, { recursive: true, force: true }); throw e; }
  return "user/" + path.basename(dir);
}
/** Lage aus den Exif-Daten eines JPEG (1 = aufrecht) */
function orientation(file) {
  try {
    const b = Buffer.alloc(1 << 17), fd = fs.openSync(file, "r"), n = fs.readSync(fd, b, 0, b.length, 0); fs.closeSync(fd); if (b.readUInt16BE(0) !== 0xffd8) return 1;
    for (let o = 2; o + 4 < n; ) {
      const mark = b.readUInt16BE(o), len = b.readUInt16BE(o + 2);
      if (mark === 0xffe1 && b.toString("latin1", o + 4, o + 8) === "Exif") {
        const t = o + 10, le = b.toString("latin1", t, t + 2) === "II", u16 = (p) => (le ? b.readUInt16LE(p) : b.readUInt16BE(p)), u32 = (p) => (le ? b.readUInt32LE(p) : b.readUInt32BE(p)), d = t + u32(t + 4);
        for (let i = 0; i < u16(d); i++) if (u16(d + 2 + i * 12) === 0x0112) return u16(d + 10 + i * 12);
        return 1;
      }
      if (mark === 0xffda || (mark & 0xff00) !== 0xff00) return 1; o += 2 + len;
    }
  } catch { /* unlesbar: aufrecht */ }
  return 1;
}
function rotate(img, t) {
  const { width: w, height: h } = img.getSize(), src = img.toBitmap(), swap = t > 4, W = swap ? h : w, H = swap ? w : h, out = Buffer.alloc(W * H * 4);
  const from = { 2: (x, y) => [w - 1 - x, y], 3: (x, y) => [w - 1 - x, h - 1 - y], 4: (x, y) => [x, h - 1 - y], 5: (x, y) => [y, x], 6: (x, y) => [y, h - 1 - x], 7: (x, y) => [w - 1 - y, h - 1 - x], 8: (x, y) => [w - 1 - y, x] }[t]; if (!from) return img;
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) { const [a, b] = from(x, y); out.writeUInt32LE(src.readUInt32LE((b * w + a) * 4), (y * W + x) * 4); }
  return nativeImage.createFromBitmap(out, { width: W, height: H });
}

async function video(file, progress, signal, unsupported) {
  const { dir, base } = folder("video", file), ext = extOf(file); let target = "video." + ext;
  try {
    const plan = ANIMATED.includes(ext) ? null : probe(file);
    if (plan) { target = "video.mp4"; await convert(file, path.join(dir, target), plan, progress, signal); } else {
      if (![...PLAYABLE, ...ANIMATED].includes(ext)) throw new Error(unsupported);
      if (["mkv", "ogv"].includes(ext)) target = "video.webm"; // der Browser erkennt den Inhalt selbst
      await copy(file, path.join(dir, target), progress, signal);
    }
    manifest(dir, "video-template.json", pretty(base, "Mein Video"));
    fs.copyFileSync(path.join(dirs.builtin, "_video", "index.html"), path.join(dir, "index.html"));
    fs.writeFileSync(path.join(dir, "main.js"), fs.readFileSync(path.join(dirs.builtin, "_video", "main.js"), "utf8").replaceAll("video.mp4", target));
  } catch (e) { fs.rmSync(dir, { recursive: true, force: true }); throw e; }
  return "user/" + path.basename(dir);
}
/** Lohnt sich das Umwandeln? Für ASCII reichen 720 Zeilen, das spart beim Abspielen viel Leistung. Ohne ffmpeg wird das Original kopiert. */
function probe(file) {
  const r = spawnSync("ffprobe", ["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name,width,height,avg_frame_rate:format=duration", "-of", "json", file], { timeout: 15000, env: clean() }); if (r.error || r.status !== 0) return null;
  try {
    const d = JSON.parse(r.stdout), v = d.streams[0], [a, b] = v.avg_frame_rate.split("/").map(Number), fps = b ? a / b : 0, small = Math.min(v.width, v.height) <= 800 && fps <= 31, ext = extOf(file);
    if (small && ((["mp4", "m4v", "mov"].includes(ext) && v.codec_name === "h264") || ext === "webm")) return null;
    return { duration: +d.format.duration || 0, fps: fps > 1 && fps <= 31 ? null : 30 };
  } catch { return null; }
}
const convert = (file, out, plan, progress, signal) => new Promise((ok, no) => {
  const p = spawn("ffmpeg", ["-v", "error", "-nostdin", "-y", "-i", file, "-map", "0:v:0", "-map", "0:a:0?", "-vf", "scale='if(gt(iw,ih),-2,min(720,iw))':'if(gt(iw,ih),min(720,ih),-2)',format=yuv420p" + (plan.fps ? ",fps=" + plan.fps : ""), "-c:v", "libx264", "-preset", "veryfast", "-crf", "21", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart", "-progress", "pipe:1", out], { env: clean(), stdio: ["ignore", "pipe", "pipe"], signal }); let err = "";
  p.stdout.on("data", (d) => { const m = /out_time_us=(\d+)/.exec(d); if (m && plan.duration) progress(Math.min(99, Math.floor(+m[1] / 1e4 / plan.duration))); }); p.stderr.on("data", (d) => { err = (err + d).slice(-400); });
  p.on("error", no); p.on("exit", (c) => (c === 0 ? ok() : no(new Error(err.trim().split("\n").pop() || "ffmpeg " + c))));
});
async function copy(a, b, progress, signal) {
  const size = fs.statSync(a).size || 1, r = fs.createReadStream(a, { highWaterMark: 1 << 20, signal }), w = fs.createWriteStream(b); let n = 0, last = -1;
  r.on("data", (c) => { n += c.length; const p = Math.floor((n * 100) / size); if (p !== last) progress((last = p)); }); await require("stream/promises").pipeline(r, w);
}

module.exports = { photo, video, isVideo, PHOTO, VIDEO };
