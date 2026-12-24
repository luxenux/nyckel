#!/usr/bin/env python3
"""Lets Nyckel update itself many times on a Mac, and times what is left to do once the new version is in place.

usage: mac-update.py NAME OLD.dmg NEXT_DIR TIMES
"""
import os, pathlib, plistlib, shutil, subprocess as sp, sys, time

name, dmg, following, times = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
app, old, new = (pathlib.Path("/Applications") / n for n in ("Nyckel.app", ".Nyckel-old.app", ".Nyckel-new.app"))
run = lambda *a: sp.run(a, capture_output=True, text=True)


def version():
    try: return plistlib.loads((app / "Contents/Info.plist").read_bytes())["CFBundleShortVersionString"]
    except Exception: return None


hub = sp.Popen([sys.executable, "packaging/pretend-release.py", "99.0.0", following], stderr=sp.DEVNULL)
keep = pathlib.Path("keep"); keep.mkdir(exist_ok=True); mount = pathlib.Path("mount").resolve(); mount.mkdir(exist_ok=True)
sp.run(["hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", mount, dmg], check=True, stdout=sp.DEVNULL)
sp.run(["cp", "-R", mount / "Nyckel.app", keep], check=True); sp.run(["hdiutil", "detach", "-force", mount], check=True, stdout=sp.DEVNULL)
bad = 0
for n in range(1, times + 1):
    run("pkill", "-x", "nyckel"); time.sleep(1)
    for d in (app, old, new): shutil.rmtree(d, ignore_errors=True)
    sp.run(["cp", "-R", keep / "Nyckel.app", "/Applications/"], check=True); first = version()
    log = open("log.txt", "w+"); sp.Popen([app / "Contents/MacOS/nyckel"], stdout=log, stderr=log, env={**os.environ, "NYCKEL_UPDATE_FROM": "http://127.0.0.1:8099"})
    end = time.time() + 60
    while version() != "99.0.0" and time.time() < end: time.sleep(0.02)
    t = time.time(); gone = disk = None
    # The check on every build looks after three seconds, so this does the same, and keeps a note of when each was done.
    while time.time() - t < 3.2:
        if gone is None and not old.exists(): gone = time.time() - t
        if disk is None and "nyckel" not in run("hdiutil", "info").stdout.lower(): disk = time.time() - t
        time.sleep(0.02)
    left = sorted(p.name for p in app.parent.iterdir() if "nyckel" in p.name.lower())
    run("pkill", "-x", "nyckel"); time.sleep(1); o = run("open", "-a", "Nyckel"); found = 0.0 if o.returncode == 0 else None; t2 = time.time()
    while found is None and time.time() - t2 < 20:
        time.sleep(0.25)
        if run("open", "-a", "Nyckel").returncode == 0: found = time.time() - t2
    time.sleep(1.5); runs = run("pgrep", "-x", "nyckel").returncode == 0; log.seek(0); said = " | ".join(log.read().split("\n")).strip(" |")
    ok = version() == "99.0.0" and left == ["Nyckel.app"] and disk is not None and o.returncode == 0 and runs; bad += not ok
    s = lambda x: "never" if x is None else f"{x:.2f}s"
    print(f"{name} {n:2} {first} {'ok ' if ok else 'BAD'} old copy gone {s(gone)}, disk image gone {s(disk)}, open by name {'at once' if o.returncode == 0 else 'after ' + s(found) + ': ' + o.stderr.strip()}, left {left}, still there after {time.time() - t:.0f}s: {old.exists()}, said: {said[:300]}", flush=True)
hub.kill(); run("pkill", "-x", "nyckel"); print(f"{name}: {times - bad} of {times} went well")
