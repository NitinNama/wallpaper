"""Holt ANGLE (libEGL.dll, libGLESv2.dll) aus einer festen Electron-Ausgabe und prüft die Prüfsumme. Aufruf: angle.py <Zielordner>"""
import hashlib, io, pathlib, sys, urllib.request, zipfile
VERSION, SHA = "45.8.2", "995589212d0daceb6e37e828dcc565765c343aba9bf2b7acbc4f912c8b1be3b3"
out = pathlib.Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
data = urllib.request.urlopen(f"https://github.com/electron/electron/releases/download/v{VERSION}/electron-v{VERSION}-win32-x64.zip").read()
if hashlib.sha256(data).hexdigest() != SHA: sys.exit("ANGLE: Prüfsumme stimmt nicht")
with zipfile.ZipFile(io.BytesIO(data)) as z:
    for n in ("libEGL.dll", "libGLESv2.dll"): (out / n).write_bytes(z.read(n)); print(n, (out / n).stat().st_size)
