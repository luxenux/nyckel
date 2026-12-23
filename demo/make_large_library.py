"""Builds a big throwaway library for speed tests: tiny one-second MP3s with full tags.
usage: python make_large_library.py OUT_DIR [ALBUMS]"""
import os, subprocess, sys, tempfile, colorsys, random
from multiprocessing import Pool
W1 = "Amber Hollow Silver Northern Velvet Distant Paper Iron Quiet Burning Hidden Electric Marble Crooked Winter Golden Salt Copper Midnight Glass Wooden Feral Lunar Broken Static Open Coastal Slow Tender Borrowed".split()
W2 = "Harbour Orchard Signal Lantern River Engine Garden Mirror Compass Shoreline Window Kingdom Machine Avenue Forest Letter Station Meridian Parade Cathedral Island Thunder Portrait Carousel Ladder Horizon Telegraph Meadow Weather Corridor".split()
ODD = ["雨のち晴れ", "Подземка", "Nattåg till Östersund", "여름밤", "Ελληνικός καφές", "Mañana, quizás", "Żółta łódź", "夜行列車", "Smörgåsbord & Söner", "שיר ערב", "ليل طويل", "Çiçek Pasajı"]
GENRES = "Ambient Techno Jazz Folk Indie Soul Classical Metal Electronic Rock Hip-Hop Country Blues Reggae Punk Disco House Dub Shoegaze Post-Rock".split()

def frame(k, v): b = b"\x03" + v.encode(); n = len(b); return k.encode() + bytes([n >> 21 & 127, n >> 14 & 127, n >> 7 & 127, n & 127]) + b"\0\0" + b
def tag(**t): b = b"".join(frame(k, v) for k, v in t.items()); n = len(b); return b"ID3\x04\0\0" + bytes([n >> 21 & 127, n >> 14 & 127, n >> 7 & 127, n & 127]) + b

def album(a):
    out, i, artists, audio, art = a; r = random.Random(i); who = artists[r.randrange(len(artists))]; name = r.choice(ODD) + f" {i}" if i % 23 == 0 else f"{r.choice(W1)} {r.choice(W2)}" + (f" {r.choice(['II', 'III', 'Live', 'Remixes'])}" if r.random() < .2 else "")
    d = f"{out}/{i // 500:02d}/{i:05d}"; os.makedirs(d, exist_ok=True); os.link(art[i % len(art)], f"{d}/cover.jpg"); g = r.choice(GENRES); y = r.randint(1965, 2026)
    for t in range(12):
        title = f"{r.choice(W1)} {r.choice(W2)}" if r.random() > .05 else r.choice(ODD)
        with open(f"{d}/{t + 1:02d}.mp3", "wb") as f: f.write(tag(TIT2=title, TPE1=who, TPE2=who, TALB=name, TRCK=f"{t + 1}/12", TDRC=str(y), TCON=g) + audio)
    return 12

if __name__ == "__main__":
    from PIL import Image, ImageDraw
    out, n = sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 5000; os.makedirs(out + "/.art", exist_ok=True); art = []
    open(out + "/.art/.ndignore", "w").close()
    for i in range(300):
        c = lambda h, l, s: tuple(int(255 * x) for x in colorsys.hls_to_rgb(h % 1, l, s)); r = random.Random(i); h = r.random(); im = Image.new("RGB", (700, 700), c(h, r.uniform(.2, .8), r.uniform(.3, .8))); d = ImageDraw.Draw(im)
        for k in range(r.randint(3, 9)): x, y, s = r.randint(0, 700), r.randint(0, 700), r.randint(60, 420); getattr(d, r.choice(["ellipse", "rectangle"]))([x - s // 2, y - s // 2, x + s // 2, y + s // 2], fill=c(h + r.uniform(-.2, .5), r.uniform(.2, .85), .6))
        p = f"{out}/.art/{i}.jpg"; im.save(p, quality=86); art.append(p)
    with tempfile.TemporaryDirectory() as t:
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=330:d=1", "-ac", "1", "-b:a", "32k", "-id3v2_version", "0", "-write_xing", "0", t + "/a.mp3"], check=True); audio = open(t + "/a.mp3", "rb").read()
    artists = [f"{random.Random(k).choice(W1)} {random.Random(k + 9999).choice(W2)}" + ("" if k % 3 else " Trio") if k % 40 else ODD[k // 40 % len(ODD)] for k in range(1200)]; artists = sorted(set(artists))
    with Pool(12) as p: print(n, "albums", sum(p.imap_unordered(album, [(out, i, artists, audio, art) for i in range(n)], chunksize=50)), "songs", len(artists), "artists")
