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
- Loops play forward and back (1 2 3 4 3 2), so there is no jump where the loop restarts.
- Needs you: the one badge goes beside the raised hand (badge.py). That image is 56 x 66: the
  40 x 52 window sits at (8, 14), so the badge has room on either side and above.

Output: final/<name>/{playing-0..5, resting, needs-you, stopped}.png
"""
import json
import os
import sys
from PIL import Image

from badge import BH, BW, badge, overlap  # noqa: F401  (badge and its size)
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


if __name__ == "__main__":
    report = {}
    only = sys.argv[1:]  # build only these musicians (all when empty)
    for name, s in BAND.items():
        if only and name not in only:
            continue
        d = f"{HERE}/final/{name}"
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
        for key in ("resting", "stopped"):
            if key in aligned:
                img, rep[key] = cut(aligned[key], origin)
                finish(img, pal, stopped=key == "stopped").save(f"{d}/{key}.png")
        if "raise_" in aligned:
            img, rep["needs-you"] = needs_you_canvas(aligned["raise_"], origin, pal)
            img.save(f"{d}/needs-you.png")
        lost = 0
        for k, i in enumerate([0, 1, 2, 3, 2, 1]):  # forward and back: no jump at the restart
            img, n = cut(loop[i], origin)
            lost = max(lost, n)
            finish(img, pal).save(f"{d}/playing-{k}.png")
        rep["playing"] = lost
        report[name] = rep
        print(name, rep)
    if not only:
        json.dump(report, open(f"{HERE}/final/clipped-pixels.json", "w"), indent=1)
