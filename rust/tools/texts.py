#!/usr/bin/env python3
"""Collects the texts of the Windows app from Loc.cs and LocMore.cs in rust/assets/texts.json.

The C# files stay the source, so that translations are only kept in one place. Run it after changing a text:
    python rust/tools/texts.py
"""
import json, pathlib, re

root = pathlib.Path(__file__).resolve().parents[2]
folder = root / "src" / "AsciiLive" / "Settings"
STRING = r'"((?:[^"\\]|\\.)*)"'
text = lambda s: json.loads('"' + s + '"')

out = {}
for m in re.finditer(r'\["(\w+)"\] = new\[\]\s*\{(.*?)\}(?=,\s*(?:\[|\}|//))', (folder / "Loc.cs").read_text("utf-8-sig"), re.S):
    parts = [text(s) for s in re.findall(STRING, m[2])]
    if len(parts) != 5:
        raise SystemExit(f"{m[1]}: {len(parts)} texts")
    for lang, s in zip(["de", "en", "tr", "es", "fr"], parts):
        out.setdefault(lang, {})[m[1]] = s
lang = None
for line in (folder / "LocMore.cs").read_text("utf-8-sig").splitlines():
    if m := re.match(r'\s*\["(\w\w)"\] = new', line):
        lang = m[1]
    elif m := re.match(r'\s*\["(\w+)"\] = ' + STRING, line):
        out.setdefault(lang, {})[m[1]] = text(m[2])
keys = set(out["en"])
for lang, t in out.items():
    if missing := keys - set(t):
        print(f"{lang}: missing {sorted(missing)}")
target = root / "rust" / "assets" / "texts.json"
target.write_text(json.dumps(out, ensure_ascii=False, indent=0) + "\n", "utf-8", newline="\n")
print(f"{len(out)} languages, {len(keys)} texts")
