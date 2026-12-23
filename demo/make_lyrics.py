#!/usr/bin/env python3
"""Writes lyrics for a few demo songs, all of them made up for this library: two word-timed TTML files
(one with a second singer, backing vocals and long notes, one in Japanese with a translation and a
pronunciation), one line-timed file and one without times.   usage: make_lyrics.py MUSIC_DIR

In the tables, | splits a word into syllables and a number after ~ stretches one."""
import os, re, sys
from xml.sax.saxutils import escape

SLOW_LIGHT = [  # start, end, singer, words, (backing start, end, words)
    (6.0, 9.6, 1, "The kitch|en fills up grad|u|al|ly", None), (10.0, 13.6, 1, "with gold that took its time~2.4", None),
    (15.2, 18.6, 1, "It left be|fore we learned to talk", None), (19.0, 23.2, 1, "it crossed eight thou|sand miles of qui|et~2", None), (23.8, 27.8, 1, "to land on your left hand~2.6", (26.0, 28.4, "on your left hand~2")),
    (30.0, 34.6, 1, "Slow light~4.5", (32.2, 35.4, "slow~2 light~3")), (35.4, 38.4, 2, "No hur|ry in it", None), (38.8, 43.4, 1, "Slow light~4.5", (41.0, 44.0, "slow~2 light~3")), (44.0, 48.4, 2, "still on its way~4", None),
    (57.0, 60.4, 2, "The ket|tle hums a mi|nor third", None), (60.8, 64.2, 2, "The win|dow hums it back~2.2", None), (65.4, 69.0, 1, "I keep the cur|tains o|pen late~2", None), (69.2, 72.6, 1, "in case the eve|ning bends~2.4", (71.0, 73.6, "in case it bends~2")), (73.8, 77.8, 1, "a|round the cor|ner of the house~2.6", None),
    (80.0, 84.6, 1, "Slow light~4.5", (82.2, 85.4, "slow~2 light~3")), (84.8, 88.0, 2, "No hur|ry in it", None), (88.4, 93.0, 1, "Slow light~4.5", None), (91.6, 95.4, 2, "stay where you are~3.5", None), (97.0, 103.0, 1, "And let it come to you~5", (100.5, 104.0, "come to you~3")),
]
PENUMBRA = [  # start, end, words, pronunciation, translation
    (4.0, 8.0, "影 の 端 で", "Kage no hashi de", "At the edge of the shadow"), (8.4, 12.8, "光 が 揺れて いる~2", "hikari ga yurete iru", "the light is swaying"), (13.4, 17.6, "名前 の ない 朝 を", "Namae no nai asa o", "A morning without a name"), (18.0, 23.0, "静か に 待って いる~2.4", "shizuka ni matte iru", "I am quietly waiting for it"),
    (30.0, 34.4, "月 が 太陽 に 触れて", "Tsuki ga taiyō ni furete", "The moon touches the sun"), (34.8, 39.6, "街 は 息 を 止めた~2.4", "machi wa iki o tometa", "and the town held its breath"), (40.2, 45.2, "君 の 横顔 だけ が", "Kimi no yokogao dake ga", "Only the side of your face"), (45.6, 51.6, "まだ 輝いて いた~3", "mada kagayaite ita", "was still shining"),
]
LANTERNS = [(5, "Paper lanterns down the stairs"), (10, "one for every name we know"), (16, "Hold the string and count to ten"), (21, "Let it go"), (33, "Someone's radio next door"), (38, "sings the part we always miss"), (44, "Hold the string and count again"), (49, "Let it go")]
WATER = "Everything you said that summer\nreaches me through water\nround at the edges\nand a little late\n\nI keep the window near the harbour\nI keep the lamp down low\nround at the edges\nand a little late"

def at(t): return f"{int(t // 60):02d}:{t % 60:06.3f}"
def words(a, b, text, joined=False):
    """Shares the time between syllables, longer ones getting more, with a short breath between words."""
    bits = []
    for i, w in enumerate(text.split(" ")):
        parts = w.split("|")
        for j, s in enumerate(parts):
            m = re.fullmatch(r"(.+?)~([\d.]+)", s); s, k = (m[1], float(m[2])) if m else (s, 1.0); bits.append((s, k * (0.7 + 0.075 * min(len(s), 6)), j == len(parts) - 1 and not joined))
    total = sum(k for _, k, _ in bits); t = a; out = ""
    for n, (s, k, gap) in enumerate(bits):
        e = t + (b - a) * k / total; stop = e - (0.05 if gap and n + 1 < len(bits) else 0); out += f'<span begin="{at(t)}" end="{at(stop)}">{escape(s)}</span>' + (" " if gap and n + 1 < len(bits) else ""); t = e
    return out
def tt(lang, dur, body, head=""):
    return f'<?xml version="1.0" encoding="UTF-8"?>\n<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" itunes:timing="Word" xml:lang="{lang}"><head><metadata><ttm:agent type="person" xml:id="v1"/><ttm:agent type="other" xml:id="v2"/>{head}</metadata></head><body dur="{at(dur)}"><div>\n{body}\n</div></body></tt>\n'

out = sys.argv[1]
def save(path, text): open(os.path.join(out, path), "w", encoding="utf-8").write(text); print(path)
rows = []
for n, (a, b, who, text, back) in enumerate(SLOW_LIGHT):
    bg = f' <span ttm:role="x-bg" begin="{at(back[0])}" end="{at(back[1])}">{words(*back)}</span>' if back else ""
    rows.append(f'<p begin="{at(a)}" end="{at(max(b, back[1] if back else 0))}" ttm:agent="v{who}" itunes:key="L{n+1}">{words(a, b, text)}{bg}</p>')
save("Oda Fenn/Slow Light/02 Slow Light.ttml", tt("en", 110, "\n".join(rows)))
def layer(tag, one, lang, col): return f'<{tag}><{one} type="subtitle" xml:lang="{lang}">' + "".join(f'<text for="L{n+1}">{escape(r[col])}</text>' for n, r in enumerate(PENUMBRA)) + f"</{one}></{tag}>"
head = '<iTunesMetadata xmlns="http://music.apple.com/lyric-ttml-internal">' + layer("translations", "translation", "en", 4) + layer("transliterations", "transliteration", "ja-Latn", 3) + "</iTunesMetadata>"
save("Sable Kinoshita/Umbra - Penumbra/05 Penumbra.ttml", tt("ja", 60, "\n".join(f'<p begin="{at(r[0])}" end="{at(r[1])}" ttm:agent="v1" itunes:key="L{n+1}">{words(r[0], r[1], r[2], joined=True)}</p>' for n, r in enumerate(PENUMBRA)), head))
save("Mira Okonjo-Hale/Paper Lanterns/02 Paper Lanterns.lrc", "\n".join(f"[{s//60:02d}:{s%60:02d}.00]{l}" for s, l in LANTERNS))
save("Oda Fenn/Slow Light/05 Through Water.txt", WATER)
