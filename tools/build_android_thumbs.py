#!/usr/bin/env python3
"""
Vorschaubilder im Hochformat für die Android-App: android/app/src/main/assets/thumbs/<id>.webp

  pip install playwright pillow
  python tools/build_android_thumbs.py [id ...]      ohne Angabe: alle

Nach jedem neuen oder geänderten Hintergrund einmal ausführen und die Bilder mit einchecken.
"""
import asyncio, functools, http.server, io, json, os, sys, threading
from PIL import Image
from playwright.async_api import async_playwright

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEST = os.path.join(ROOT, "android", "app", "src", "main", "assets", "thumbs")
W, H = 360, 640
# Sekunden bis zum Bild, wo der Anfang noch nicht viel zeigt
LATER = {"feuerwerk": 5, "silvester": 12, "tinte": 9, "terminal": 22, "systemstart": 14, "code-editor": 40, "fehlersuche": 40, "benchmark": 40, "netzwerk": 25, "matrix": 14, "neonwolf": 3.6, "neonkolibri": 3.6, "neonkrake": 3.6}


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a):
        pass


async def main():
    ids = sys.argv[1:] or sorted(d for d in os.listdir(os.path.join(ROOT, "wallpapers")) if d[0] != "_")
    os.makedirs(DEST, exist_ok=True)
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=ROOT))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    todo = list(ids)
    async with async_playwright() as p:
        opt = {"args": ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist", "--no-sandbox"]}
        if os.environ.get("CHROME"):
            opt["executable_path"] = os.environ["CHROME"]
        b = await p.chromium.launch(**opt)

        async def work():
            while todo:
                i = todo.pop(0)
                c = await b.new_context(viewport={"width": 412, "height": 732}, device_scale_factor=1.75)
                pg = await c.new_page()
                drawn = i.startswith("zeichnung-")  # Zeichnungen: das fertige Bild
                await pg.goto(f"http://127.0.0.1:{srv.server_port}/wallpapers/{i}/index.html?lang=en&mobile=1" + ("&still=1" if drawn else "&hour=16.8" if i == "zeitbaum" else ""))
                await pg.wait_for_function("window.AsciiLive && AsciiLive._ready", timeout=30000)
                if drawn:
                    await pg.wait_for_timeout(1500)
                else:
                    await pg.evaluate(f"() => {{ AsciiLive.setPaused(true); AsciiLive._sim({LATER.get(i, 6)}); }}")
                im = Image.open(io.BytesIO(await pg.screenshot(timeout=60000))).convert("RGB").resize((W, H), Image.LANCZOS)
                free = json.load(open(os.path.join(ROOT, "wallpapers", i, "wallpaper.json"), encoding="utf-8")).get("free")
                if not free:  # verkleinerte Zeichen wirken dunkler als auf dem Bildschirm: etwas aufhellen
                    im = im.point([round(255 * (v / 255) ** 0.75) for v in range(256)] * 3)
                im.save(os.path.join(DEST, i + ".webp"), "WEBP", quality=70, method=6)
                await c.close()

        await asyncio.gather(work(), work())
        await b.close()
    print(f"{len(ids)} Bilder in {os.path.relpath(DEST, ROOT)}")

asyncio.run(main())
