"""Build the band's final 1x state images, every state of a musician on one fixed canvas.

PixelLab drew every pose; this script only aligns, recolours and places the badge:
- Alignment: each source is on a 56 px canvas (character states, edits) or a larger loop canvas
  (68-76 px, the same figure plus room to move). Each image is matched onto the musician's
  playing pose, then cut to one 40 x 52 window whose floor is the playing pose's feet.
- Palette: every pixel is mapped to the nearest colour of the musician's playing pose plus the
  band palette, so new states don't bring stray colours.
- Stopped: one step darker (x0.82).
- Lit edge: a very dark pixel whose upper-left neighbour is empty gets lifted, so hair and
  trousers keep their outline on the dark coral Needs you rows.
- Loops play forward and back (1 2 3 4 3 2), so there is no jump where the loop restarts. The violin and the cello
  (DRAWN) play a whole stroke instead: finished frames with Blender's motion, copied as they are.
- Needs you: the one badge goes beside the raised hand (badge.py). That image is 56 x 66: the
  40 x 52 window sits at (8, 14), so the badge has room on either side and above.
- The Assieme palette, last: every pixel goes to art/palette/assieme.hex. A shipped musician's colours follow the
  palette pass done by hand in PixelLab's editor (29 Nov, commit 3c4b661f), recorded in palette-map.json; any
  other colour goes to its nearest palette colour (CIELAB).
- Breathing: resting-1 is resting with the shoulders 1 px lower under a still head (BREATH: the box the editor
  moved). Bobbing: needs-you-1 and -2 raise the "!" bubble (bob.py).
- Hand fixes made after the build (FIXES, RECOLOURS, hand-edits.json) are replayed, so a rebuild keeps them.

Output: final/<name>/{playing-0..5 (0..7 for DRAWN), resting, resting-1, needs-you, needs-you-1, needs-you-2, stopped}.png
    python3 art/band/states/build.py [--out <scratch folder>] [musician...]
"""
import json
import os
import sys
from PIL import Image

from badge import BH, BW, badge, overlap  # noqa: F401  (badge and its size)
from bob import bob
from pathlib import Path
from PIL import ImageOps

HERE = os.path.dirname(os.path.abspath(__file__))
A = os.path.join(HERE, "..")
T, T3 = f"{HERE}/tries", f"{HERE}/tries/v3"
W, H = 40, 52          # the list slot
NW, NH, NX, NY = 56, 66, 8, 14  # Needs you canvas and where the slot sits in it

BAND = {
    "pianist": dict(play=f"{A}/pianist/playing.png", resting=f"{A}/pianist/resting.png", raise_=f"{T3}/pianist-raise.png", stopped=f"{T3}/pianist-stopped.png", loop=f"{A}/pianist/loop-{{}}.png"),
    "reviewer": dict(play=f"{HERE}/reviewer/idle.png", resting=f"{HERE}/reviewer/resting.png", raise_=f"{T}/reviewer-raise.png", stopped=f"{T3}/reviewer-stopped.png", loop=f"{HERE}/reviewer/loop-{{}}.png"),
    "violin": dict(play=f"{A}/picks/violin-pick.png", resting=f"{HERE}/violin/resting.png", raise_=f"{T}/violin-raise.png", stopped=f"{T3}/violin-stopped.png", loop=f"{HERE}/violin/loop-{{}}.png"),
    "cello": dict(play=f"{A}/picks/cello-pick.png", resting=f"{T3}/cello-resting.png", raise_=f"{T}/cello-raise.png", stopped=f"{T3}/cello-stopped4.png", loop=f"{HERE}/cello/loop-{{}}.png"),
    "bass": dict(play=f"{HERE}/bass/idle.png", resting=f"{HERE}/bass/resting.png", raise_=f"{T}/bass-raise.png", stopped=f"{T3}/bass-stopped4.png", loop=f"{HERE}/bass/loop-{{}}.png"),
    "timpani": dict(play=f"{HERE}/timpani/idle.png", resting=f"{HERE}/timpani/resting.png", raise_=f"{T}/timpani-raise.png", stopped=f"{T3}/timpani-stopped.png", loop=f"{HERE}/timpani/loop-{{}}.png"),
    "flute": dict(play=f"{T3}/flute-long-a.png", resting=f"{HERE}/flute/resting.png", raise_=f"{T}/flute-raise.png", stopped=f"{T3}/flute-stopped.png", loop=f"{HERE}/flute/loop-{{}}.png"),
    "clarinet": dict(play=f"{HERE}/clarinet/idle.png", resting=f"{HERE}/clarinet/resting.png", raise_=f"{T}/clarinet-raise.png", stopped=f"{T3}/clarinet-stopped.png", loop=f"{HERE}/clarinet/loop-{{}}.png"),
    "trumpet": dict(play=f"{HERE}/trumpet/idle.png", resting=f"{HERE}/trumpet/resting.png", raise_=f"{T}/trumpet-raise.png", stopped=f"{T3}/trumpet-stopped.png", loop=f"{HERE}/trumpet/loop-{{}}.png"),
    "harp": dict(play=f"{HERE}/harp/idle.png", resting=f"{HERE}/harp/resting.png", raise_=f"{HERE}/harp/needs-you.png", stopped=f"{HERE}/harp/stopped.png", loop=f"{HERE}/harp/loop-{{}}.png"),
    "horn": dict(play=f"{HERE}/horn/idle.png", resting=f"{HERE}/horn/resting.png", raise_=f"{HERE}/horn/needs-you.png", stopped=f"{HERE}/horn/stopped.png", loop=f"{HERE}/horn/loop-{{}}.png"),
    "tuba": dict(play=f"{HERE}/tuba/idle.png", resting=f"{HERE}/tuba/resting.png", raise_=f"{HERE}/tuba/needs-you.png", stopped=f"{HERE}/tuba/stopped.png", loop=f"{HERE}/tuba/loop-{{}}.png"),
    "conductor": dict(play=f"{A}/picks/conductor-pick.png", resting=f"{T3}/conductor-resting.png", raise_=None, stopped=None, loop=f"{HERE}/conductor/loop-{{}}.png"),
}

# The band palette from the pixel art brief (the Needs you palette used for every state).
PALETTE = ["#fbfbf8", "#f5f5f2", "#e8e7e6", "#c9c6bf", "#8e8c8b", "#646261", "#4f4d4c", "#2b2a28", "#171717", "#e3f1fb", "#bfdff7", "#8ec5f0", "#5fa6e6", "#2f84d8", "#1a6fd1", "#d6e4f0", "#afc6dc", "#c9e6a0", "#9fd08a", "#6fb85e", "#549f4b", "#3c7f3a", "#2a5f2e", "#1b4224", "#fff1b8", "#f9d84a", "#f4c430", "#e0a21a", "#b8791a", "#e8c79a", "#c8955e", "#9c6a3c", "#6e4526", "#432a17", "#fbe6a2", "#e3b94f", "#b58a2e", "#f6d7bf", "#e2b08e", "#b77b57", "#7f4e33", "#4e2f1f", "#4a4950", "#3b3a40", "#26252b", "#141418"]
PAL = [tuple(int(h[i:i + 2], 16) for i in (1, 3, 5)) for h in PALETTE]  # no coral: coral is the badge's only


HEX = [l.strip() for l in open(os.path.join(HERE, "..", "..", "palette", "assieme.hex")) if l.strip()]
ASSIEME = [tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) for h in HEX]
PASS = json.load(open(os.path.join(HERE, "palette-map.json")))  # musician -> {built colour: palette colour}
# "badge": the Needs you badge's colours as the shipped band's pass maps them, for every musician (3c4b661f)
# The box (left, top, right, bottom, inclusive) whose pixels each musician's resting-1 takes from one row higher.
BREATH = {"bass": (14, 14, 20, 19), "cello": (4, 16, 16, 21), "clarinet": (11, 18, 25, 23), "flute": (18, 16, 27, 20),
          "pianist": (3, 20, 14, 25), "reviewer": (8, 19, 24, 24), "timpani": (4, 14, 11, 21),
          "trumpet": (12, 15, 22, 23), "violin": (7, 19, 18, 22),
          "harp": (9, 20, 14, 24), "horn": (12, 18, 20, 22), "tuba": (5, 15, 14, 20)}
# Hand fixes made in PixelLab's editor after a build: (musician, file) -> {(x, y): palette colour}.
FIXES = {(name, f"playing-{k}"): {(13, 18): "#9c6a3c"} for name, k in (("timpani", 1), ("timpani", 5))}  # the mallet head meets its stick (0a17bf47)
# Musicians whose playing, resting and needs-you poses sit this many rows lower than the shared window (their feet
# rest 1 px above stopped's floor otherwise): the violinist moved down to row 51 in PixelLab's editor (BAND-8).
DROP = {"violin": 1}
DRAWN = {"violin": 8, "cello": 8}  # musician -> frames in <name>/blender-*.png, already 40 x 52 and on the palette
# Hand edits made in PixelLab's editor on final/ (19 Dec review fixes): "musician/file" -> {"why": [...], "px": {"x,y":
# "#rrggbbaa"}}, replayed last. `build.py --record "why" <musician>` adds the pixels where final/ differs from a build.
HAND = json.load(open(os.path.join(HERE, "hand-edits.json")))
# Colour maps made in the editor: (musician, file) -> (box, {from: to}), applied at once inside the box.
RECOLOURS = {("horn", "needs-you"): ((20, 33, 40, 51), {"#e8e7e6": "#e3b94f", "#e3b94f": "#e0a21a", "#e0a21a": "#b8791a"})}  # the horn read washed out: one step darker along the brass ramp


def lab(c):
    def lin(v):
        v /= 255
        return ((v + 0.055) / 1.055) ** 2.4 if v > 0.04045 else v / 12.92
    r, g, b = map(lin, c)
    x, y, z = (r * 0.4124 + g * 0.3576 + b * 0.1805) / 0.95047, r * 0.2126 + g * 0.7152 + b * 0.0722, (r * 0.0193 + g * 0.1192 + b * 0.9505) / 1.08883
    f = lambda t: t ** (1 / 3) if t > 0.008856 else 7.787 * t + 16 / 116  # noqa: E731
    return (116 * f(y) - 16, 500 * (f(x) - f(y)), 200 * (f(y) - f(z)))


ASSIEME_LAB = [(lab(c), c) for c in ASSIEME]


def to_palette(im, name):
    """The last step: every pixel on the Assieme palette (the musician's recorded pass, else the nearest in CIELAB)."""
    known = {tuple(int(k[i:i + 2], 16) for i in (1, 3, 5)): tuple(int(v[i:i + 2], 16) for i in (1, 3, 5))
             for k, v in {**PASS["badge"], **PASS.get(name, {})}.items()}
    out = im.copy()
    px = out.load()
    for y in range(out.height):
        for x in range(out.width):
            r, g, b, a = px[x, y]
            if a:
                c = (r, g, b)
                if c not in known:
                    L = lab(c)
                    known[c] = min(ASSIEME_LAB, key=lambda q: sum((u - v) ** 2 for u, v in zip(q[0], L)))[1]
                px[x, y] = known[c] + (255,)
    return out


def breathe(im, box):
    """resting-1: the pixels in box taken from one row higher (the shoulders drop 1 px)."""
    out = im.copy()
    l, t, r, b = box
    for y in range(t, b + 1):
        for x in range(l, r + 1):
            out.putpixel((x, y), im.getpixel((x, y - 1)))
    return out


def save(im, d, name, file):
    im = to_palette(im, name)
    if (name, file) in RECOLOURS:
        (l, t, r, b), colours = RECOLOURS[name, file]
        hx = lambda h: tuple(int(h[i:i + 2], 16) for i in (1, 3, 5)) + (255,)  # noqa: E731
        swap, src = {hx(k): hx(v) for k, v in colours.items()}, im.copy()
        for y in range(t, b + 1):
            for x in range(l, r + 1):
                if src.getpixel((x, y)) in swap:
                    im.putpixel((x, y), swap[src.getpixel((x, y))])
    for (x, y), c in FIXES.get((name, file), {}).items():
        im.putpixel((x, y), tuple(int(c[i:i + 2], 16) for i in (1, 3, 5)) + (255,))
    for xy, c in HAND.get(f"{name}/{file}", {}).get("px", {}).items():
        im.putpixel(tuple(map(int, xy.split(","))), tuple(int(c[i:i + 2], 16) for i in (1, 3, 5, 7)))
    im.save(f"{d}/{file}.png")
    return im


def rgba(p):
    return Image.open(p).convert("RGBA")


def colours(im):
    return {p[:3] for p in im.getdata() if p[3]}


def remap(im, pal):
    out = im.copy()
    px = out.load()
    cache = {}
    for y in range(out.height):
        for x in range(out.width):
            r, g, b, a = px[x, y]
            if not a:
                continue
            c = (r, g, b)
            if c not in cache:
                cache[c] = min(pal, key=lambda q: (q[0] - r) ** 2 + (q[1] - g) ** 2 + (q[2] - b) ** 2)
            px[x, y] = cache[c] + (255,)
    return out


def darker(im, k=0.82):
    out = im.copy()
    px = out.load()
    for y in range(out.height):
        for x in range(out.width):
            r, g, b, a = px[x, y]
            if a:
                px[x, y] = (int(r * k), int(g * k), int(b * k), a)
    return out


def lit_edge(im, lift=28, dark=60):
    """Lift very dark pixels on the upper-left silhouette edge by one step."""
    out = im.copy()
    src, px = im.load(), out.load()
    for y in range(out.height):
        for x in range(out.width):
            r, g, b, a = src[x, y]
            if not a or max(r, g, b) > dark:
                continue
            nb = [(x - 1, y), (x, y - 1), (x - 1, y - 1)]
            if any(not (0 <= i < im.width and 0 <= j < im.height) or not src[i, j][3] for i, j in nb):
                px[x, y] = (min(r + lift, 255), min(g + lift, 255), min(b + lift, 255), a)
    return out


def match(ref, im):
    """Offset (dx, dy) that puts im onto ref's canvas: the shift with the most matching opaque pixels."""
    if im.size == ref.size:
        return 0, 0
    best, off = -1, (0, 0)
    rp, ip = ref.load(), im.load()
    rpts = [(x, y) for y in range(ref.height) for x in range(ref.width) if rp[x, y][3]]
    for dy in range(-(im.height - ref.height) - 2, 3):
        for dx in range(-(im.width - ref.width) - 2, 3):
            s = 0
            for x, y in rpts[::3]:
                X, Y = x - dx, y - dy
                if 0 <= X < im.width and 0 <= Y < im.height and ip[X, Y][3] and ip[X, Y][:3] == rp[x, y][:3]:
                    s += 1
            if s > best:
                best, off = s, (dx, dy)
    return off


PAD = 20  # working canvas margin, so nothing is lost before the window is cut


def place(im, off):
    """Put im on a 96 px working canvas, shifted onto the playing pose."""
    c = Image.new("RGBA", (96, 96))
    c.paste(im, (off[0] + PAD, off[1] + PAD), im)
    return c


def cut(im56, origin, w=W, h=H, ox=0, oy=0):
    x0, y0 = origin
    out = Image.new("RGBA", (w, h))
    out.paste(im56.crop((x0 - ox, y0 - oy, x0 - ox + w, y0 - oy + h)), (0, 0))
    lost = sum(1 for p in im56.getdata() if p[3]) - sum(1 for p in out.getdata() if p[3])
    return out, lost


def finish(im, pal, stopped=False):
    im = remap(im, pal)
    im = lit_edge(im)
    return darker(im) if stopped else im


def needs_you_canvas(raised56, origin, pal):
    body, lost = cut(raised56, origin, NW, NH, NX, NY)
    body = finish(body, pal)
    # badge beside the raised hand: lowest clear spot, tail pointing at the hand
    top = body.getbbox()[1]
    xs = [x for x in range(body.width) if body.getpixel((x, top))[3]]
    hand = xs[len(xs) // 2]
    for lift in range(BH):
        y = top - 2 - lift
        for dx in range(2, 7):
            for b, x in ((badge, hand + dx), (ImageOps.mirror(badge), hand - dx - BW + 1)):
                if x >= 0 and x + BW <= NW and y >= 0 and overlap(body, x, y) == 0:
                    body.alpha_composite(b, (x, y))
                    return body, lost
    raise ValueError("no clear spot for the badge")


def record(why, names):
    """Add to hand-edits.json the pixels where final/ differs from a fresh build: resting-1 only after resting is
    recorded (it is built from resting), and never the bobbing frames (bob.py makes them from needs-you)."""
    import subprocess
    import tempfile
    for derived in (False, True):
        with tempfile.TemporaryDirectory() as out:
            subprocess.run([sys.executable, __file__, "--out", out, *names], check=True, capture_output=True)
            for name in names:
                for f in sorted(os.listdir(f"{out}/{name}")):
                    if f.startswith("needs-you-") or (f == "resting-1.png") != derived:
                        continue
                    a, b = rgba(f"{out}/{name}/{f}"), rgba(f"{HERE}/final/{name}/{f}")
                    px = {f"{x},{y}": "#%02x%02x%02x%02x" % b.getpixel((x, y)) for y in range(b.height) for x in range(b.width)
                          if a.getpixel((x, y)) != b.getpixel((x, y)) and (a.getpixel((x, y))[3] or b.getpixel((x, y))[3])}
                    if px:
                        e = HAND.setdefault(f"{name}/{f[:-4]}", {"why": [], "px": {}})
                        e["why"] += [why] if why not in e["why"] else []
                        e["px"].update(px)
                        print(name, f, len(px), "px")
        json.dump(HAND, open(os.path.join(HERE, "hand-edits.json"), "w"), indent=1, sort_keys=True)


if __name__ == "__main__":
    report = {}
    args = sys.argv[1:]
    if args[:1] == ["--record"]:
        record(args[1], args[2:])
        sys.exit()
    out = args[args.index("--out") + 1] if "--out" in args else f"{HERE}/final"  # a scratch folder, to diff against final/
    only = [a for a in args if a != "--out" and a != out]  # build only these musicians (all when empty)
    for name, s in BAND.items():
        if only and name not in only:
            continue
        d = f"{out}/{name}"
        os.makedirs(d, exist_ok=True)
        play = rgba(s["play"])
        pal = sorted(colours(play) | set(PAL))
        aligned = {}
        for key in ("resting", "stopped", "raise_"):
            if s[key]:
                im = rgba(s[key])
                aligned[key] = place(im, match(play, im))
        off = match(play, rgba(s["loop"].format(0)))
        loop = [place(rgba(s["loop"].format(i)), off) for i in range(1, 5)]
        # one window for every state: centred on all of them, floor on the lowest foot
        boxes = [im.getbbox() for k, im in aligned.items() if k != "raise_"] + [im.getbbox() for im in loop]
        l, r = min(b[0] for b in boxes), max(b[2] for b in boxes)
        bottom = max(b[3] for b in boxes)
        origin = ((l + r) // 2 - W // 2, bottom - H)
        rep = {"union_width": r - l}
        low = (origin[0], origin[1] - DROP.get(name, 0))  # the window over a pose that sits lower
        for key in ("resting", "stopped"):
            if key in aligned:
                img, rep[key] = cut(aligned[key], origin if key == "stopped" else low)
                img = save(finish(img, pal, stopped=key == "stopped"), d, name, key)
                if key == "resting" and name in BREATH:
                    save(breathe(img, BREATH[name]), d, name, "resting-1")
        if "raise_" in aligned:
            img, rep["needs-you"] = needs_you_canvas(aligned["raise_"], low, pal)
            save(img, d, name, "needs-you")
            bob(Path(d) / "needs-you.png")
        lost = 0
        for k, i in enumerate([0, 1, 2, 3, 2, 1]):  # forward and back: no jump at the restart
            img, n = cut(loop[i], low)
            lost = max(lost, n)
            if name not in DRAWN:
                save(finish(img, pal), d, name, f"playing-{k}")
        for k in range(DRAWN.get(name, 0)):
            rgba(f"{HERE}/{name}/blender-{k}.png").save(f"{d}/playing-{k}.png")
        rep["playing"] = lost
        report[name] = rep
        print(name, rep)
    if not only:
        json.dump(report, open(f"{out}/clipped-pixels.json", "w"), indent=1)
