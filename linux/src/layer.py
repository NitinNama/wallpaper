#!/usr/bin/env python3
"""ascii live: Wallpaper auf der Hintergrund-Ebene von Wayland (wlr-layer-shell), für Sway, Hyprland, COSMIC und Verwandte.

Wird von der App gestartet und bekommt über die Standardeingabe JSON-Zeilen:
  open {key, monitor}  url {key, url}  reload/close {key}  msg {key, data}  pause {key, on}  menu {key, items}
Zurück gehen {ev: monitors|loaded|menu|pick}. Gezeigt werden nur Adressen der App auf 127.0.0.1.
"""
import json, os, signal, sys, threading
import gi

try:
    gi.require_version("Gtk", "3.0"); gi.require_version("Gdk", "3.0"); gi.require_version("GtkLayerShell", "0.1")
    try: gi.require_version("WebKit2", "4.1")
    except ValueError: gi.require_version("WebKit2", "4.0")
    from gi.repository import Gdk, GLib, Gtk, GtkLayerShell, WebKit2
except (ValueError, ImportError) as e:
    print(e, file=sys.stderr); sys.exit(3)

SHIM = """(() => { const list = new Set();
  for (const k of ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel"]) try { delete window[k]; Object.defineProperty(window, k, { value: undefined }); } catch (e) { /* gibt es nicht */ }
  Object.defineProperty(window, "__asciiPost", { value: (data) => { for (const f of [...list]) f({ data }); } });
  window.chrome = { webview: { addEventListener: (t, f) => { if (t === "message") list.add(f); }, removeEventListener: (t, f) => list.delete(f) } };
})();"""


def say(**o): sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()


class Wall:
    def __init__(self, key, monitor):
        self.key, self.event = key, None
        w = self.win = Gtk.Window()
        GtkLayerShell.init_for_window(w)
        GtkLayerShell.set_namespace(w, "asciilive")
        GtkLayerShell.set_layer(w, GtkLayerShell.Layer.BOTTOM if os.environ.get("ASCIILIVE_LAYER") == "bottom" else GtkLayerShell.Layer.BACKGROUND)
        GtkLayerShell.set_monitor(w, monitor)
        for e in (GtkLayerShell.Edge.LEFT, GtkLayerShell.Edge.RIGHT, GtkLayerShell.Edge.TOP, GtkLayerShell.Edge.BOTTOM): GtkLayerShell.set_anchor(w, e, True)
        GtkLayerShell.set_exclusive_zone(w, -1)
        m = WebKit2.UserContentManager()
        m.add_script(WebKit2.UserScript.new(SHIM, WebKit2.UserContentInjectedFrames.TOP_FRAME, WebKit2.UserScriptInjectionTime.START, None, None))
        v = self.view = WebKit2.WebView.new_with_user_content_manager(m)
        s = v.get_settings()
        s.set_enable_webgl(True); s.set_enable_developer_extras(False); s.set_media_playback_requires_user_gesture(False); s.set_javascript_can_open_windows_automatically(False)
        s.set_hardware_acceleration_policy(WebKit2.HardwareAccelerationPolicy.ALWAYS)
        v.set_background_color(Gdk.RGBA(0, 0, 0, 1))
        v.connect("load-changed", lambda _, e: say(ev="loaded", key=key) if e == WebKit2.LoadEvent.FINISHED else None)
        v.connect("decide-policy", self.policy)
        v.connect("permission-request", lambda _, r: (r.deny(), True)[1])
        v.connect("web-process-terminated", lambda *_: GLib.timeout_add(1500, lambda: (v.reload(), False)[1]))
        v.connect("context-menu", lambda *_: True)  # stattdessen das eigene Menü
        v.connect("button-press-event", self.press)
        w.add(v); w.show_all()

    def policy(self, _, d, kind):
        if kind == WebKit2.PolicyDecisionType.NEW_WINDOW_ACTION: d.ignore(); return True
        if kind == WebKit2.PolicyDecisionType.NAVIGATION_ACTION:
            u = d.get_navigation_action().get_request().get_uri()
            if not u.startswith(("http://127.0.0.1:", "about:", "blob:", "data:")): d.ignore(); return True
        return False

    def press(self, _, event):
        if event.button != 3: return False
        self.event = event.copy(); say(ev="menu", key=self.key); return True

    def menu(self, items):
        m = Gtk.Menu()
        for i in items:
            if i.get("sep"): e = Gtk.SeparatorMenuItem()
            else:
                e = Gtk.MenuItem(label=i["label"]); e.set_sensitive(i.get("on", True)); e.connect("activate", lambda _, n=i["id"]: say(ev="pick", id=n))
            m.append(e)
        m.show_all(); m.attach_to_widget(self.view); m.popup_at_pointer(self.event)
        self.shown = m

    def js(self, code):
        if hasattr(self.view, "evaluate_javascript"): self.view.evaluate_javascript(code, -1, None, None, None, None, None)
        else: self.view.run_javascript(code, None, None, None)


walls, display = {}, Gdk.Display.get_default()
if display is None or not GtkLayerShell.is_supported(): print("Dieser Desktop bietet keine Ebenen an (wlr-layer-shell)", file=sys.stderr); sys.exit(4)


def monitors(*_):
    out = []
    for i in range(display.get_n_monitors()):
        m = display.get_monitor(i); g = m.get_geometry()
        out.append(dict(index=i, name=" ".join(x for x in (m.get_manufacturer(), m.get_model()) if x), x=g.x, y=g.y, w=g.width, h=g.height, primary=bool(m.is_primary())))
    say(ev="monitors", list=out)


def handle(o):
    op, key = o.get("op"), o.get("key"); w = walls.get(key)
    if op == "open":
        if w: w.win.destroy()
        m = display.get_monitor(o["monitor"])
        if m: walls[key] = Wall(key, m)
    elif not w: return
    elif op == "url": w.view.load_uri(o["url"])
    elif op == "reload": w.view.reload()
    elif op == "msg": w.js("window.__asciiPost && __asciiPost(" + json.dumps(o["data"]) + ")")
    elif op == "pause": w.js("window.AsciiLive && AsciiLive.setPaused && AsciiLive.setPaused(" + ("true" if o["on"] else "false") + ")")
    elif op == "menu": w.menu(o["items"])
    elif op == "close": walls.pop(key).win.destroy()


def safe(line):
    try: handle(json.loads(line))
    except Exception as e: print(repr(e), file=sys.stderr)
    return False


def read():
    for line in sys.stdin: GLib.idle_add(safe, line)
    GLib.idle_add(Gtk.main_quit)  # die App ist weg


signal.signal(signal.SIGTERM, signal.SIG_DFL)
threading.Thread(target=read, daemon=True).start()
display.connect("monitor-added", monitors); display.connect("monitor-removed", monitors)
monitors()
Gtk.main()
