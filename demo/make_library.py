"""Builds a fictional music library: original names, procedural covers, synthesized audio.
usage: python make_library.py OUT_DIR"""
import sys, os, subprocess, numpy as np
from multiprocessing import Pool
import covers as C
SR = 44100
ALBUMS = [
 ("Halden Voss", "Saltwater Arithmetic", 2024, "Ambient", C.saltwater, ["Low Water Mark", "Counting Gulls", "Brine", "The Lighthouse Keeps Time", "Undertow, Carried", "Nine Fathoms", "Remainder"], "mp3"),
 ("Pallas & Rook", "Borrowed Weather", 2025, "Indie", C.weather, ["Pressure Drop, 4 a.m.", "Isobars", "Your Coat, My Rain", "A Front Moving In", "Barometer", "Clearing Later"], "mp3"),
 ("The Quiet Engines", "Night Shift Botany", 2023, "Electronic", C.botany, ["Greenhouse, Lights Off", "Chlorophyll", "Moonflower Protocol", "Root Access", "Fern Theory", "Pollen Count", "Overwinter", "Six O'Clock Petals"], "flac"),
 ("Ilse Marrow", "Glass Orchard", 2025, "Dream Pop", C.orchard, ["Windfall", "Every Pear a Lantern", "Ladder Season", "Glass Orchard", "Wasps in September", "Cider Light", "Bare Branches"], "mp3"),
 ("Tomasz Bielak", "Kilometre Zero", 2022, "Techno", C.kilometre, ["Departure Board", "Overpass", "Kilometre Zero", "Sodium Lamps", "Hard Shoulder", "Ring Road Ritual"], "mp3"),
 ("Juniper Static", "Low Sun, Long Shadow", 2024, "Downtempo", C.dunes, ["Heat Shimmer", "Dust Has a Memory", "Low Sun", "Caravanserai Radio", "Long Shadow", "Cool of the Evening"], "mp3"),
 ("Oda Fenn", "Tidal Rooms", 2023, "Neoclassical", C.rooms, ["Anteroom", "The Blue Corridor", "Tidal Rooms", "A Door Left Open", "Sill", "Plaster and Salt", "Vestibule"], "flac"),
 ("Caro Linde", "Copper Hour", 2021, "Jazz", C.copper, ["Quarter To", "Copper Hour", "Slow Hands", "The Clockmaker's Daughter Leaves", "Verdigris", "Quarter Past"], "mp3"),
 ("Nightjar Assembly", "Field of Small Fires", 2025, "Post-Rock", C.fires, ["Tinder", "Field of Small Fires", "Embers Speak in Turns", "Smoke Signals to No One", "Banked Coals", "First Frost"], "flac"),
 ("Sable Kinoshita", "Umbra / Penumbra", 2024, "Ambient", C.umbra, ["First Contact", "Umbra", "Second Contact", "Totality", "Penumbra", "Last Contact"], "mp3"),
 ("Ferro Lune", "Magnetic North", 2022, "Synth", C.magnetic, ["Declination", "Lodestone", "Magnetic North", "Iron Filings", "Compass Rose", "Drift"], "mp3"),
 ("Halden Voss", "The Long Exposure", 2021, "Ambient", C.exposure, ["Shutter", "Headlights on the Ridge", "Bulb Mode", "The Long Exposure", "Grain", "Afterimage"], "mp3"),
 ("Mira Okonjo-Hale", "Eleven Doors", 2023, "Soul", C.doors, ["Knock Twice", "Hallway Song", "Eleven Doors", "Borrowed Key", "Threshold", "The Yellow One", "Nobody's Porch", "Leave It Ajar"], "mp3"),
 ("Ilse Marrow", "Winter Circuitry", 2022, "Dream Pop", C.circuitry, ["Cold Start", "Winter Circuitry", "Solder & Snow", "Static Mittens", "Thaw Sequence"], "mp3"),
 ("Juniper Static", "Concrete Garden", 2020, "Downtempo", C.concrete, ["Weeds Win", "Concrete Garden", "Rebar Ivy", "Rooftop Tomatoes", "Puddle Study"], "opus"),
 ("Ferro Lune", "Perihelion", 2025, "Synth", C.perihelion, ["Closest Approach", "Slingshot", "Perihelion", "Tail of Ice", "Radio Silence", "Outbound"], "mp3"),
 ("Oda Fenn", "Slow Light", 2025, "Neoclassical", C.slowlight, ["Refraction No. 1", "Slow Light", "Honey", "Refraction No. 2", "Through Water", "Evening, Bent"], "mp3"),
 ("The Quiet Engines", "Signal Moth", 2025, "Electronic", C.moth, ["Porch Lamp", "Signal Moth", "Dust on the Wing", "Frequency of Small Things", "Silk Antenna", "Burnt Filament"], "mp3"),
 ("Tomasz Bielak", "Harbour Lines", 2020, "Techno", C.harbour, ["Gantry", "Harbour Lines", "Tugboat", "Container Stack", "Slack Tide"], "mp3"),
 ("Mira Okonjo-Hale", "Paper Lanterns", 2020, "Soul", C.lanterns, ["Matchbook", "Paper Lanterns", "Red Thread", "Street Food & Starlight", "Drift Home"], "mp3"),
]
LRC = {"Slow Light": [
 (4, "The kitchen fills up gradually"), (10, "with gold that took its time"), (17, "it left before we learned to talk"), (23, "it crossed eight thousand miles of quiet"),
 (30, "to land on your left hand"), (37, "Slow light"), (41, "no hurry in it"), (46, "slow light"), (50, "still on its way"),
 (57, "The kettle hums a minor third"), (63, "the window hums it back"), (70, "I keep the curtains open late"), (76, "in case the evening bends"), (83, "around the corner of the house"),
 (90, "Slow light"), (94, "no hurry in it"), (99, "slow light"), (103, "stay where you are"), (112, "and let it come to you")]}
SCALES = {"Techno": [0, 3, 5, 7, 10], "Electronic": [0, 2, 3, 7, 10], "Synth": [0, 2, 4, 7, 9]}

def synth(seed, genre, secs):
    r = np.random.default_rng(seed); n = int(secs * SR); t = np.arange(n) / SR; out = np.zeros((2, n)); beat = {"Techno": 126, "Electronic": 104, "Synth": 98, "Soul": 82, "Jazz": 92, "Post-Rock": 76, "Indie": 100}.get(genre, 66)
    bl = 60 / beat; root = 110 * 2 ** (r.integers(-4, 4) / 12); sc = SCALES.get(genre, [0, 2, 3, 5, 7, 8, 10]); bar = bl * 4
    k = max(1, int(secs / bar)); energy = np.interp(np.linspace(0, 1, k), np.linspace(0, 1, 9), np.concatenate([[.25], r.uniform(.35, 1, 7), [.2]])); env_e = np.interp(t, (np.arange(k) + .5) * bar, energy)
    prog = r.integers(0, len(sc), 4)
    for b in range(k):
        i0 = int(b * bar * SR); i1 = min(n, int((b + 1.35) * bar * SR)); tt = t[i0:i1] - t[i0]; L = len(tt)
        if L < 100: continue
        e = np.minimum(1, tt / .5) * np.clip((tt[-1] - tt) / (bar * .4), 0, 1)
        for v, off in enumerate([0, 2, 4]):
            d = prog[b % 4] + off; f = root * 2 ** ((sc[d % len(sc)] + 12 * (d // len(sc))) / 12)
            for ch, det in ((0, .997), (1, 1.003)):
                w = np.sin(6.2832 * f * det * tt) + .35 * np.sin(12.566 * f * tt + v) + .12 * np.sin(18.85 * f * det * tt); out[ch, i0:i1] += .085 * w * e
    step = bl / 2 if beat > 80 else bl
    for s in range(int(secs / step) - 1):
        if r.random() < .55 * energy[min(k - 1, int(s * step / bar))] + .1:
            i0 = int(s * step * SR); L = min(n - i0, int(.9 * SR)); tt = t[:L]; d = r.integers(0, 10); f = root * 4 * 2 ** ((sc[d % len(sc)] + 12 * (d // len(sc)) - 12) / 12); w = np.sin(6.2832 * f * tt + 1.2 * np.sin(6.2832 * f * 2 * tt) * np.exp(-tt * 9)) * np.exp(-tt * 5) * .16; p = r.uniform(.25, .75)
            out[0, i0:i0 + L] += w * p; out[1, i0:i0 + L] += w * (1 - p)
    if beat > 72:
        for s in range(int(secs / bl) - 1):
            en = energy[min(k - 1, int(s * bl / bar))]
            if en < .5: continue
            i0 = int(s * bl * SR); L = min(n - i0, int(.32 * SR)); tt = t[:L]; kick = np.sin(6.2832 * (48 * tt + 9 * (1 - np.exp(-tt * 30)))) * np.exp(-tt * 11) * .5
            if beat > 110 or s % 2 == 0: out[:, i0:i0 + L] += kick
            j0 = int((s + .5) * bl * SR); L = min(n - j0, int(.08 * SR)); out[:, j0:j0 + L] += r.standard_normal(L) * np.exp(-t[:L] * 60) * .09
    out *= .35 + .65 * env_e; out *= np.minimum(1, t / 1.5) * np.minimum(1, (secs - t) / 3); return np.tanh(out * 1.3) * .85

def job(a):
    d, artist, album, year, genre, i, title, seed, fmt, total = a
    secs = float(np.random.default_rng(seed).uniform(118, 214)); path = f"{d}/{i+1:02d} {title.replace('/', '-')}.{fmt}"; pcm = (synth(seed, genre, secs).T * 32767).astype('<i2').tobytes()
    enc = {"mp3": ["-c:a", "libmp3lame", "-b:a", "160k", "-id3v2_version", "3"], "flac": ["-c:a", "flac", "-sample_fmt", "s16"], "opus": ["-c:a", "libopus", "-b:a", "112k"]}[fmt]
    meta = sum((["-metadata", f"{k}={v}"] for k, v in dict(title=title, artist=artist, album_artist=artist, album=album, date=year, genre=genre, track=f"{i+1}/{total}").items()), [])
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "s16le", "-ar", str(SR), "-ac", "2", "-i", "-", *enc, *meta, path], input=pcm, check=True)
    if title in LRC: open(path.rsplit('.', 1)[0] + ".lrc", "w").write("\n".join(f"[{s//60:02d}:{s%60:02d}.00]{l}" for s, l in LRC[title]))
    return path

if __name__ == "__main__":
    out = sys.argv[1]; jobs = []; art = []
    for n, (artist, album, year, genre, fn, tracks, fmt) in enumerate(ALBUMS):
        d = f"{out}/{artist}/{album.replace('/', '-')}"; os.makedirs(d, exist_ok=True); art.append((fn, n + 11, f"{d}/cover.jpg"))
        jobs += [(d, artist, album, year, genre, i, t, n * 100 + i, fmt, len(tracks)) for i, t in enumerate(tracks)]
    with Pool(16) as p:
        p.starmap(C.save, art); done = p.map(job, jobs, chunksize=1)
    r = np.random.default_rng(5)
    for name, k in [("Late trains", 14), ("Rain on the skylight", 11), ("Sunday, no plans", 17), ("Deep work", 22)]:
        with open(f"{out}/{name}.m3u", "w") as f: f.write("#EXTM3U\n#PLAYLIST:%s\n" % name + "\n".join(os.path.relpath(x, out) for x in r.choice(done, k, replace=False)))
    print(len(ALBUMS), "albums", len(done), "tracks")
