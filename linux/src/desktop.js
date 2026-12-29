// Der Desktop unter X11 (und XWayland): Wallpaper-Fenster ganz nach unten legen und merken, wo man sie gerade nicht sieht.
// Spricht direkt mit dem X-Server (Paket "x11", reines JavaScript), damit nichts nachinstalliert werden muss.
"use strict";
const x11 = require("x11"), fs = require("fs"), { log } = require("./env");

const GRID_X = 32, GRID_Y = 18, COVER = 0.96;
/** Diese Fensterverwalter kennen keine Desktop-Fenster. Dort läuft das Wallpaper an ihnen vorbei (override-redirect). */
const PLAIN = /^(i3|bspwm|dwm|awesome|herbstluftwm|spectrwm|qtile|xmonad|LG3D|leftwm|sxwm|cwm|dk|ratpoison|stumpwm)/i;

let X = null, root = 0, atoms = {}, wm = "", tried = 0;
const call = (fn, ...a) => new Promise((ok) => { try { X[fn](...a, (e, r) => ok(e ? null : r)); } catch { ok(null); } });
const ATOMS = ["_NET_CLIENT_LIST_STACKING", "_NET_CLIENT_LIST", "_NET_WM_STATE", "_NET_WM_STATE_HIDDEN", "_NET_WM_STATE_FULLSCREEN", "_NET_WM_STATE_BELOW", "_NET_WM_STATE_STICKY", "_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER",
  "_NET_WM_WINDOW_TYPE", "_NET_WM_WINDOW_TYPE_DESKTOP", "_NET_WM_WINDOW_TYPE_DOCK", "_NET_WM_WINDOW_TYPE_NOTIFICATION", "_NET_WM_WINDOW_TYPE_TOOLTIP", "_NET_WM_DESKTOP", "_NET_CURRENT_DESKTOP", "_NET_WM_OPAQUE_REGION", "_NET_WM_WINDOW_OPACITY",
  "_NET_SUPPORTING_WM_CHECK", "_NET_WM_NAME", "_NET_FRAME_EXTENTS", "_GTK_FRAME_EXTENTS", "UTF8_STRING", "CARDINAL", "ATOM", "_MOTIF_WM_HINTS"];

async function connect() {
  if (X) return true;
  if (!process.env.DISPLAY || Date.now() - tried < 5000) return false;
  tried = Date.now();
  const d = await new Promise((ok) => { const c = x11.createClient((e, d) => ok(e ? null : d)); c.on("error", (e) => { if (e && e.message && !/bad ?(window|drawable|match)/i.test(e.message)) log("X11: " + e.message); ok(null); }); c.on("end", () => { X = null; }); });
  if (!d) return false;
  X = d.client; root = d.screen[0].root;
  for (const n of ATOMS) atoms[n] = await call("InternAtom", false, n);
  const chk = await longs(root, "_NET_SUPPORTING_WM_CHECK"), n = chk && chk[0] ? await call("GetProperty", 0, chk[0], atoms._NET_WM_NAME, 0, 0, 64) : null;
  wm = n && n.data ? n.data.toString("utf8") : "";
  return true;
}
async function longs(win, name, max = 1024) {
  const p = await call("GetProperty", 0, win, atoms[name], 0, 0, max);
  if (!p || !p.data || p.data.length < 4) return null;
  const out = []; for (let i = 0; i + 4 <= p.data.length; i += 4) out.push(p.data.readUInt32LE(i));
  return out;
}
const put = (win, name, type, values) => { const b = Buffer.alloc(values.length * 4); values.forEach((v, i) => b.writeUInt32LE(v >>> 0, i * 4)); X.ChangeProperty(0, win, atoms[name], atoms[type], 32, b); };

const plain = () => !wm || PLAIN.test(wm);
/** Vor dem Anzeigen: Fenster als Teil des Desktops kennzeichnen. area in Gerätepixeln. */
async function prepare(win) {
  if (!(await connect())) return;
  put(win, "_NET_WM_WINDOW_TYPE", "ATOM", [atoms._NET_WM_WINDOW_TYPE_DESKTOP]);
  put(win, "_NET_WM_STATE", "ATOM", [atoms._NET_WM_STATE_BELOW, atoms._NET_WM_STATE_STICKY, atoms._NET_WM_STATE_SKIP_TASKBAR, atoms._NET_WM_STATE_SKIP_PAGER]);
  put(win, "_MOTIF_WM_HINTS", "_MOTIF_WM_HINTS", [2, 0, 0, 0, 0]); // ohne Rahmen
  put(win, "_NET_WM_DESKTOP", "CARDINAL", [0xffffffff]);
  X.ChangeWindowAttributes(win, { overrideRedirect: plain() ? 1 : 0 }); // Chromium selbst würde immer am Fensterverwalter vorbeigehen; unter GNOME läge das Fenster dann über allem
  await call("GetGeometry", win); // abwarten, bis der Server alles übernommen hat
}
/**
 * Nach dem Anzeigen: genaue Lage und Reihenfolge. Fensterverwalter halten Desktop-Fenster unter allen anderen. Untereinander soll unseres
 * oben liegen, sonst verdeckt es das Hintergrundbild von Xfce, Cinnamon oder KDE, das ebenfalls ein Desktop-Fenster ist.
 */
async function settle(win, area, below) {
  if (!(await connect())) return;
  X.MoveResizeWindow(win, area.x, area.y, area.width, area.height);
  if (plain() || below) X.LowerWindow(win); else X.RaiseWindow(win);
}

/**
 * Liegt ein anderes Desktop-Fenster (mit den Symbolen) über unserem, bekommt es die Mausereignisse. Dann wird nachgesehen, wo der
 * Zeiger steht, wie unter Windows. Unter Wayland erfährt man das nicht.
 */
let icons = new Set();
async function pointer() {
  if (!X || !icons.size) return null;
  const p = await call("QueryPointer", root); if (!p) return null;
  return { x: p.rootX, y: p.rootY, over: icons.has(p.child), down: !!(p.keyMask & 0x100) };
}
async function top(w) { for (let i = 0; i < 8; i++) { const t = await call("QueryTree", w); if (!t || t.parent === root || !t.parent) return w; w = t.parent; } return w; }

/** Rechtecke aller Fenster, die den Desktop verdecken können: sichtbar, auf dieser Arbeitsfläche, nicht durchsichtig, nicht unsere. */
async function windows(own) {
  if (!(await connect())) return null;
  const list = (await longs(root, "_NET_CLIENT_LIST_STACKING", 4096)) || (await longs(root, "_NET_CLIENT_LIST", 4096));
  if (!list) return null;
  const cur = await longs(root, "_NET_CURRENT_DESKTOP"), out = [], desk0 = [];
  await Promise.all(list.map(async (w) => {
    if (own.has(w)) return;
    const [state, type, desk, geo, op] = await Promise.all([longs(w, "_NET_WM_STATE"), longs(w, "_NET_WM_WINDOW_TYPE"), longs(w, "_NET_WM_DESKTOP"), call("GetGeometry", w), longs(w, "_NET_WM_WINDOW_OPACITY")]);
    if (geo && type && type[0] === atoms._NET_WM_WINDOW_TYPE_DESKTOP) desk0.push(top(w));
    if (!geo || (state && state.includes(atoms._NET_WM_STATE_HIDDEN)) || (op && op[0] < 0xfa000000)) return;
    if (type && type.some((t) => [atoms._NET_WM_WINDOW_TYPE_DESKTOP, atoms._NET_WM_WINDOW_TYPE_DOCK, atoms._NET_WM_WINDOW_TYPE_NOTIFICATION, atoms._NET_WM_WINDOW_TYPE_TOOLTIP].includes(t))) return;
    if (desk && cur && desk[0] !== 0xffffffff && desk[0] !== cur[0]) return;
    const [at, attr, frame, opaque] = await Promise.all([call("TranslateCoordinates", w, root, 0, 0), call("GetWindowAttributes", w), longs(w, "_NET_FRAME_EXTENTS"), geo.depth === 32 ? longs(w, "_NET_WM_OPAQUE_REGION") : null]);
    if (!at || !attr || attr.mapState !== 2) return; // 2 = wirklich zu sehen
    const full = !!state && state.includes(atoms._NET_WM_STATE_FULLSCREEN);
    if (geo.depth === 32 && !full) { // Fenster mit Alphakanal: nur, was sie selbst als deckend melden. Durchsichtige Terminals zählen nicht.
      for (let i = 0; opaque && i + 3 < opaque.length; i += 4) if (opaque[i + 2] > 40 && opaque[i + 3] > 40) out.push({ x: at.destX + opaque[i], y: at.destY + opaque[i + 1], width: opaque[i + 2], height: opaque[i + 3], full });
      return;
    }
    const [l, r, t, b] = frame && frame.length > 3 && !full ? frame : [0, 0, 0, 0];
    if (geo.width >= 50 && geo.height >= 50) out.push({ x: at.destX - l, y: at.destY - t, width: geo.width + l + r, height: geo.height + t + b, full });
  }));
  icons = new Set(await Promise.all(desk0));
  return out;
}

/** @param screens [{key, bounds, work}] in Gerätepixeln  @returns Set der Schlüssel, auf denen der Desktop nicht zu sehen ist */
function hidden(screens, rects, opt) {
  const out = new Set();
  for (const s of screens) {
    const b = s.bounds, wa = s.work;
    if (opt.fullscreen && rects.some((r) => r.x <= b.x && r.y <= b.y && r.x + r.width >= b.x + b.width && r.y + r.height >= b.y + b.height)) { out.add(s.key); continue; }
    if (!opt.covered) continue;
    let n = 0;
    for (let gy = 0; gy < GRID_Y; gy++) for (let gx = 0; gx < GRID_X; gx++) {
      const px = wa.x + ((gx + 0.5) * wa.width) / GRID_X, py = wa.y + ((gy + 0.5) * wa.height) / GRID_Y;
      if (rects.some((r) => px >= r.x && px < r.x + r.width && py >= r.y && py < r.y + r.height)) n++;
    }
    if (n >= GRID_X * GRID_Y * COVER) out.add(s.key);
  }
  return out;
}

/** Läuft der Rechner gerade auf Akku? */
function onBattery() {
  const dir = "/sys/class/power_supply/";
  try {
    let ac = null, bat = false;
    for (const n of fs.readdirSync(dir)) {
      const read = (f) => { try { return fs.readFileSync(dir + n + "/" + f, "utf8").trim(); } catch { return ""; } }, type = read("type");
      if (type === "Mains" || type === "USB") { if (read("online") === "1") ac = true; else if (ac === null) ac = false; }
      if (type === "Battery" && read("scope") !== "Device" && read("status") === "Discharging") bat = true;
    }
    return bat && ac !== true;
  } catch { return false; }
}

const windowId = (w) => w.getNativeWindowHandle().readUInt32LE(0);
module.exports = { pointer, connect, prepare, settle, windows, hidden, onBattery, windowId, manager: () => wm };
