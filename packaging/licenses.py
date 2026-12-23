#!/usr/bin/env python3
"""Collects the licenses of everything built into the program.   usage: packaging/licenses.py OUT_FILE"""
import json, re, subprocess, sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
host = re.search(r"host: (\S+)", subprocess.check_output(["rustc", "-vV"], text=True))[1]
m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--all-features", "--filter-platform", host], cwd=root))
by = {p["id"]: p for p in m["packages"]}; nodes = {n["id"]: n for n in m["resolve"]["nodes"]}; seen = set(); todo = [m["resolve"]["root"]]
while todo:  # everything that ends up in the program, not what only tests use
    i = todo.pop()
    if i not in seen: seen.add(i); todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] != "dev" for k in d["dep_kinds"])]
crates = sorted((by[i] for i in seen if i != m["resolve"]["root"]), key=lambda p: (p["name"], p["version"])); texts = {}
def add(text, who): texts.setdefault(re.sub(r"\s+", " ", text).strip(), (text.strip(), []))[1].append(who)
for p in crates:
    d = Path(p["manifest_path"]).parent
    for f in sorted({*d.glob("*"), *d.glob("openssl/LICENSE*")}):
        if f.is_file() and re.match(r"(licen[sc]e|copying|notice|unlicense)", f.name, re.I): add(f.read_text("utf-8", "replace"), f"{p['name']} {p['version']}")
add((root / "assets/Rubik-OFL.txt").read_text("utf-8"), "Rubik (font)")
with open(sys.argv[1], "w", encoding="utf-8") as o:
    o.write("Nyckel is free software under the GNU General Public License, version 3 or later. It is built with the\nsoftware below. The source of each part is at the address beside it.\n\n")
    for p in crates: o.write(f"{p['name']} {p['version']}, {p['license'] or 'see below'}, {p['repository'] or 'https://crates.io/crates/' + p['name']}\n")
    for text, who in texts.values(): o.write("\n" + "=" * 100 + "\n" + ", ".join(dict.fromkeys(who)) + "\n" + "=" * 100 + "\n\n" + text + "\n")
print(f"{len(crates)} parts, {len(texts)} license texts")
