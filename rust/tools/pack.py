"""Builds AsciiLive and puts everything it needs into dist/AsciiLive-native and a ZIP.

    python rust/tools/pack.py           build and pack
    python rust/tools/pack.py --libs    only fetch the two libraries next to the built programs, for `cargo run`
"""
import hashlib, io, json, pathlib, shutil, subprocess, sys, urllib.request, zipfile

RUST = pathlib.Path(__file__).resolve().parents[1]
ROOT = RUST.parent
OUT = ROOT / "dist" / "AsciiLive-native"
# ANGLE translates WebGL to Direct3D. This is the build that Avalonia uses, about 5 MB with only the Direct3D 11 part.
ANGLE = "https://www.nuget.org/api/v2/package/Avalonia.Angle.Windows.Natives/2.1.27548.20260419"
ANGLE_DLL = "runtimes/win-x64/native/av_libglesv2.dll"
ANGLE_SHA = "53191a77fe783cd757ca7767077c2a64a662e7043777a5b4ab74980d4a0b73e3"


def cargo(*args, **more):
    return subprocess.run(["cargo", *args], cwd=RUST, check=True, **more)


def metadata():
    target = "x86_64-pc-windows-msvc" if "msvc" in subprocess.run(["rustc", "-vV"], capture_output=True, text=True).stdout else "x86_64-pc-windows-gnu"
    return json.loads(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", target, capture_output=True, text=True, encoding="utf8").stdout)


def shipped(meta):
    """All packages that end up in the program, without those that only help to build it"""
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen, open_ = set(), [meta["resolve"]["root"]]
    while open_:
        i = open_.pop()
        if i not in seen:
            seen.add(i)
            open_ += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    seen.discard(meta["resolve"]["root"])
    return sorted((p for p in meta["packages"] if p["id"] in seen), key=lambda p: p["name"])


def libraries(meta):
    """av_libglesv2.dll (WebGL) and WebView2Loader.dll (gallery), kept in rust/target/libs"""
    libs = RUST / "target" / "libs"
    libs.mkdir(parents=True, exist_ok=True)
    angle = libs / "av_libglesv2.dll"
    if not angle.exists() or hashlib.sha256(angle.read_bytes()).hexdigest() != ANGLE_SHA:
        with urllib.request.urlopen(ANGLE, timeout=120) as r:
            package = zipfile.ZipFile(io.BytesIO(r.read()))
        data = package.read(ANGLE_DLL)
        if hashlib.sha256(data).hexdigest() != ANGLE_SHA:
            sys.exit("av_libglesv2.dll is not the expected file")
        angle.write_bytes(data)
        (libs / "ANGLE.txt").write_bytes(package.read("LICENSE"))
    source = next(p for p in meta["packages"] if p["name"] == "webview2-com-sys")
    shutil.copy2(pathlib.Path(source["manifest_path"]).parent / "x64" / "WebView2Loader.dll", libs)
    return libs


def notices(meta, libs):
    line = "=" * 80
    parts = ["AsciiLive contains or comes with the following software.\n"]
    for name, file in (("ANGLE (av_libglesv2.dll)", libs / "ANGLE.txt"), ("WebView2 loader (WebView2Loader.dll)", RUST / "assets/licenses/WebView2.txt")):
        parts.append(f"{line}\n{name}\n{line}\n{file.read_text(encoding='utf8', errors='replace').strip()}\n")
    for p in shipped(meta):
        folder = pathlib.Path(p["manifest_path"]).parent
        texts = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(("licen", "copying", "notice"))]
        texts += [f for f in (folder / "quickjs" / "LICENSE",) if f.exists()]
        parts.append(f"{line}\n{p['name']} {p['version']}: {p['license']}, {p['repository'] or ''}\n{', '.join(p['authors'])}\n{line}\n" + "\n\n".join(f.read_text(encoding="utf8", errors="replace").strip() for f in texts) + "\n")
    return "\n".join(parts)


def main():
    meta = metadata()
    libs = libraries(meta)
    if "--libs" in sys.argv:
        for kind in ("debug", "release"):
            (RUST / "target" / kind).mkdir(exist_ok=True)
            for f in libs.glob("*.dll"):
                shutil.copy2(f, RUST / "target" / kind)
        return
    cargo("build", "--release", "--locked")
    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir(parents=True)
    shutil.copy2(RUST / "target/release/asciilive.exe", OUT / "AsciiLive.exe")
    for f in libs.glob("*.dll"):
        shutil.copy2(f, OUT)
    for name in ("wallpapers", "ui"):
        shutil.copytree(ROOT / name, OUT / name)
    for name in ("README.md", "LICENSE"):
        shutil.copy2(ROOT / name, OUT)
    (OUT / "THIRD-PARTY.txt").write_text(notices(meta, libs), encoding="utf8")
    target = ROOT / "dist" / "AsciiLive-native-win-x64.zip"
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in sorted(OUT.rglob("*")):
            if f.is_file():
                z.write(f, f.relative_to(OUT))
    print(f"{target}  {target.stat().st_size / 1e6:.1f} MB")


main()
