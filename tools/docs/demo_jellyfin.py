#!/usr/bin/env python3
"""Demo catalogue for README screenshots: the test Jellyfin (tools/testi/mock_jellyfin.py) with invented
English titles and generated artwork instead of the test data. Not a test server; nothing here is real media.

Usage: python3 tools/docs/demo_jellyfin.py   (listens on 127.0.0.1:$JF_PORT, default 9200)
Artwork is drawn into $DEMO_DIR (default /tmp/deplex-demo) on start.
"""
import importlib.util
import math
import os
import random
import shutil
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
DEMO = os.environ.get("DEMO_DIR", "/tmp/deplex-demo")
FONT_BOLD = next((f for f in ("/usr/share/fonts/opentype/inter/Inter-Bold.otf",
                              "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf") if os.path.exists(f)), None)
FONT = next((f for f in ("/usr/share/fonts/opentype/inter/Inter-Medium.otf",
                         "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf") if os.path.exists(f)), None)

# (key, title, year, rating, genres, palette (sky top, sky bottom, land), overview)
MOVIES = [
    ("m1", "The Long Polar Night", 2025, "K-12", ["Drama"], ("#0b1d3a", "#3d6e9c", "#0a1424"),
     "A lighthouse keeper on the edge of the Arctic waits out sixty days without sunrise."),
    ("m2", "Reindeer Road", 2024, "K-7", ["Adventure", "Family"], ("#f2b57a", "#f7e1c4", "#5b4636"),
     "Two siblings follow the spring migration across the fells to bring their grandmother home."),
    ("m3", "Glass Harbour", 2023, "K-16", ["Thriller"], ("#14232e", "#5a8a8f", "#0d171e"),
     "A harbour pilot finds a ship that should not exist, frozen into the winter ice."),
    ("m4", "Midsummer Static", 2025, "K-12", ["Comedy"], ("#ffcf6b", "#ff8f70", "#3b2b4a"),
     "A small-town radio station has one bright night to win back its listeners."),
    ("m5", "Copper Valley", 2022, "K-16", ["Western", "Drama"], ("#7a2e1d", "#e0a15e", "#2b1a14"),
     "The last mine in the valley closes, and the town decides who it wants to be."),
    ("m6", "Salt & Snow", 2024, "K-7", ["Documentary"], ("#cfe3f0", "#ffffff", "#7d97a8"),
     "A year with the fishing families of a northern coast, from storm season to calm."),
    ("m7", "Lantern Bay", 2021, "S", ["Animation", "Family"], ("#1e2a5a", "#7b5ea7", "#121733"),
     "A lantern maker's daughter lights the way for a lost whale."),
    ("m8", "The Fell Walker", 2023, "K-12", ["Drama"], ("#3c5a46", "#a8c3a0", "#1d2b22"),
     "After forty years in the city, a retired teacher walks the trail she left behind."),
    ("m9", "Aurora Signal", 2025, "K-16", ["Science fiction"], ("#05140f", "#1f6e57", "#030a08"),
     "Researchers at a remote observatory decode a pattern hidden in the northern lights."),
    ("m10", "Ice Road Bakery", 2024, "S", ["Comedy", "Family"], ("#f4d6d9", "#fff4e8", "#8a6b5a"),
     "A baker delivers bread across a frozen lake, one stubborn customer at a time."),
]
SERIES = [
    ("s1", "Northern Line", 2025, "K-12", ["Drama"], ("#101b2d", "#4f7ea8", "#0a111d"), 2, 6,
     "Night trains, long distances and the people who keep them running."),
    ("s2", "Tundra Kitchen", 2024, "S", ["Food", "Documentary"], ("#e9c46a", "#f4f1de", "#6b4f2a"), 1, 8,
     "A travelling chef cooks with what each village has in the cupboard."),
    ("s3", "The Quiet Islands", 2023, "K-16", ["Mystery"], ("#2b2d42", "#8d99ae", "#1a1b29"), 2, 5,
     "On an archipelago without roads, everyone knows everyone — almost."),
]
ALBUMS = [
    ("a1", "Midnight Sun Sessions", "The Fell Ensemble", 2024, ["Folk"], ("#f7a072", "#fde4cf", "#3a2e39")),
    ("a2", "Frost Lines", "Kaamos Quartet", 2023, ["Jazz"], ("#1b263b", "#778da9", "#0d1b2a")),
]


def hexrgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def mix(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def landscape(w, h, palette, seed, aurora=False):
    """Gradient sky, a soft sun or moon and three layers of fells."""
    rnd = random.Random(seed)
    top, bottom, land = (hexrgb(c) for c in palette)
    img = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(img)
    for y in range(h):
        d.line([(0, y), (w, y)], fill=mix(top, bottom, y / h))
    glow = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    g = ImageDraw.Draw(glow)
    cx, cy, r = int(w * rnd.uniform(0.25, 0.75)), int(h * rnd.uniform(0.18, 0.38)), int(min(w, h) * 0.09)
    g.ellipse([cx - r * 3, cy - r * 3, cx + r * 3, cy + r * 3], fill=(255, 245, 220, 40))
    g.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(255, 248, 232, 210))
    if aurora:
        for k in range(3):
            pts = [(x, int(h * (0.22 + 0.06 * k) + math.sin(x / w * 6 + k) * h * 0.05)) for x in range(0, w + 20, 20)]
            g.line(pts, fill=(120, 255, 190, 70), width=int(h * 0.05))
    img = Image.alpha_composite(img.convert("RGBA"), glow.filter(ImageFilter.GaussianBlur(min(w, h) * 0.02)))
    d = ImageDraw.Draw(img)
    for layer in range(3):
        base = h * (0.58 + 0.12 * layer)
        amp = h * (0.16 - 0.035 * layer)
        color = mix(mix(top, bottom, 0.6), land, 0.45 + 0.27 * layer)
        pts, x, y = [(0, h)], 0, base - rnd.uniform(0, amp)
        while x <= w + 40:
            pts.append((x, y))
            x += rnd.uniform(w * 0.05, w * 0.14)
            y = base - amp * abs(math.sin(x / w * rnd.uniform(2, 4) + layer)) - rnd.uniform(0, amp * 0.3)
        pts.append((w, h))
        d.polygon(pts, fill=color + (255,))
    return img.convert("RGB")


def text(d, xy, s, size, bold=True, fill=(255, 255, 255), anchor="ls"):
    f = ImageFont.truetype(FONT_BOLD if bold else FONT, size) if (FONT_BOLD and FONT) else ImageFont.load_default()
    d.text(xy, s, font=f, fill=fill, anchor=anchor)


def poster(path, title, year, palette, seed, w=600, h=900, aurora=False):
    img = landscape(w, h, palette, seed, aurora=aurora)
    shade = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shade)
    for y in range(int(h * 0.62), h):
        sd.line([(0, y), (w, y)], fill=(0, 0, 0, int(170 * (y - h * 0.62) / (h * 0.38))))
    img = Image.alpha_composite(img.convert("RGBA"), shade)
    d = ImageDraw.Draw(img)
    words, lines, cur = title.upper().split(), [], ""
    for wd in words:
        if len(cur) + len(wd) > 12 and cur:
            lines.append(cur)
            cur = wd
        else:
            cur = (cur + " " + wd).strip()
    lines.append(cur)
    y = h - 70 - 58 * (len(lines) - 1)
    for ln in lines:
        text(d, (40, y), ln, 52)
        y += 58
    text(d, (40, h - 30), str(year), 26, bold=False, fill=(230, 230, 230))
    img.convert("RGB").save(path, quality=88)


def square(path, title, artist, palette, seed):
    img = landscape(600, 600, palette, seed)
    d = ImageDraw.Draw(img)
    text(d, (36, 520), title, 40)
    text(d, (36, 565), artist, 26, bold=False, fill=(235, 235, 235))
    img.save(path, quality=88)


def make_art():
    os.makedirs(DEMO, exist_ok=True)
    # Video and image files the test server streams (copied as-is, they are synthetic test media).
    src = os.path.join(REPO, "tools", "testi", "media")
    for name in os.listdir(src):
        p = os.path.join(src, name)
        if os.path.isfile(p) and not os.path.exists(os.path.join(DEMO, name)):
            shutil.copy(p, os.path.join(DEMO, name))
    landscape(1280, 720, ("#0b1d3a", "#4b7fb0", "#0a1424"), 7, aurora=True).save(os.path.join(DEMO, "tausta.jpg"), quality=88)
    for i, (key, title, year, *_rest) in enumerate(MOVIES):
        poster(os.path.join(DEMO, f"{key}.jpg"), title, year, _rest[2], 100 + i, aurora=key == "m9")
    for i, (key, title, year, _r, _g, pal, *_x) in enumerate(SERIES):
        poster(os.path.join(DEMO, f"{key}.jpg"), title, year, pal, 200 + i)
    for i, (key, title, artist, _y, _g, pal) in enumerate(ALBUMS):
        square(os.path.join(DEMO, f"{key}.jpg"), title, artist, pal, 300 + i)


def load_mock():
    os.environ.setdefault("JF_MEDIA", DEMO)
    spec = importlib.util.spec_from_file_location("mock_jellyfin", os.path.join(REPO, "tools", "testi", "mock_jellyfin.py"))
    mj = importlib.util.module_from_spec(spec)
    sys.modules["mock_jellyfin"] = mj
    spec.loader.exec_module(mj)
    return mj


def seed(mj):
    T = mj.TICKS
    mj.ITEMS.clear()
    for n, (key, title, year, rating, genres, _pal, overview) in enumerate(MOVIES):
        mj.add_item(Id=mj.gid(key), Name=title, Type="Movie", Library="Movies", ProductionYear=year, OfficialRating=rating,
                    CommunityRating=round(6.4 + (n * 0.37) % 2.4, 1), RunTimeTicks=(88 + n * 7) * 60 * T,
                    Container="webm", Media="webm", Overview=overview, Genres=genres,
                    DateCreated=f"2026-10-{28 - n:02d}T10:00:00Z", Cover=os.path.join(DEMO, f"{key}.jpg"), Backdrop=True)
    for n, (key, title, year, rating, genres, _pal, seasons, eps, overview) in enumerate(SERIES):
        sid = mj.gid(key)
        mj.add_item(Id=sid, Name=title, Type="Series", Library="Shows", ProductionYear=year, OfficialRating=rating,
                    Overview=overview, Genres=genres, DateCreated=f"2026-10-{27 - n * 2:02d}T10:00:00Z", IsFolder=True,
                    ChildCount=seasons, Cover=os.path.join(DEMO, f"{key}.jpg"), Backdrop=True)
        for s in range(1, seasons + 1):
            se = mj.gid(f"{key}:s{s}")
            mj.add_item(Id=se, Name=f"Season {s}", Type="Season", Library="Shows", SeriesId=sid, SeriesName=title,
                        IndexNumber=s, IsFolder=True, ChildCount=eps, OfficialRating=rating,
                        DateCreated=f"2026-10-{27 - n * 2:02d}T10:00:00Z", Cover=os.path.join(DEMO, f"{key}.jpg"))
            for e in range(1, eps + 1):
                mj.add_item(Id=mj.gid(f"{key}:s{s}e{e}"), Name=f"Episode {e}", Type="Episode", Library="Shows",
                            SeriesId=sid, SeriesName=title, SeasonId=se, ParentIndexNumber=s, IndexNumber=e,
                            OfficialRating=rating, RunTimeTicks=45 * 60 * T, Container="mkv", Media="mkv",
                            Overview=f"{title}, season {s}, episode {e}.", DateCreated=f"2026-10-{27 - n * 2:02d}T10:00:00Z",
                            Cover=os.path.join(DEMO, f"{key}.jpg"))
    for n, (key, title, artist, year, genres, _pal) in enumerate(ALBUMS):
        ar = mj.gid(f"artist:{key}")
        mj.add_item(Id=ar, Name=artist, Type="MusicArtist", Library="Music", Genres=genres, IsFolder=True,
                    DateCreated="2026-10-10T10:00:00Z", Cover=os.path.join(DEMO, f"{key}.jpg"))
        al = mj.gid(key)
        mj.add_item(Id=al, Name=title, Type="MusicAlbum", Library="Music", ProductionYear=year, Genres=genres,
                    AlbumArtist=artist, AlbumArtists=[mj.ref(ar)], Artists=[artist], IsFolder=True, ChildCount=3,
                    DateCreated=f"2026-10-{20 - n:02d}T10:00:00Z", Cover=os.path.join(DEMO, f"{key}.jpg"))
        for t in range(1, 4):
            mj.add_item(Id=mj.gid(f"{key}:t{t}"), Name=f"Track {t}", Type="Audio", MediaType="Audio", Library="Music",
                        Album=title, AlbumId=al, AlbumArtist=artist, AlbumArtists=[mj.ref(ar)], Artists=[artist],
                        ArtistItems=[mj.ref(ar)], ParentIndexNumber=1, IndexNumber=t, ProductionYear=year, Genres=genres,
                        RunTimeTicks=12 * T, Container="mp3", Media="mp3", DateCreated="2026-10-10T10:00:00Z", NoImage=True)


if __name__ == "__main__":
    make_art()
    mj = load_mock()
    seed(mj)
    srv = mj.ThreadingHTTPServer(("127.0.0.1", mj.PORT), mj.H)
    print(f"demo Jellyfin http://127.0.0.1:{mj.PORT} ({len(mj.ITEMS)} items, art in {DEMO})", file=sys.stderr, flush=True)
    srv.serve_forever()
