"""The pictures on top of the sheets, drawn at 1x (the app shows them at 2x).

Outdoor scenes are the Stage view's mountains and village at dusk; its layers stand closer together here, because a
header is only 64 to 116 rows high. Improve this team and "no teams" are backstage.

Run: uv run --with pillow python art/sheets/scenes.py
"""
from collections import Counter
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[2]
ASSETS = ROOT / "app/src/assets"
SCENE = ROOT / "art/stage-view/art/scene"
OUT = ASSETS / "sheets"

SKY = [tuple(bytes.fromhex(c)) for c in "4b1a24 6a232c 842f36 9f4540 bd6450 d9925f".split()]
FLOOR = (0xE6, 0xAE, 0x94)
BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]


def load(path):
    return Image.open(path).convert("RGBA")


def paste(im, sprite, x, y):
    layer = Image.new("RGBA", im.size)
    layer.paste(sprite, (x, y))
    im.alpha_composite(layer)


def bottom(im, sprite, cx, by):
    """The sprite's drawn pixels, centred on `cx`, with their last row above `by`."""
    sprite = sprite.crop(sprite.getbbox())
    paste(im, sprite, cx - sprite.width // 2, by - sprite.height)


def village():
    """The village without the soft hills behind it: they would hide the mountains here."""
    im = load(SCENE / "village-dusk.png")
    p = im.load()
    colours = Counter(p[x, y] for y in range(14, 74) for x in range(480) if p[x, y][3])
    hill = {c for c, _ in colours.most_common(4)}
    seen, todo = set(), [(x, 0) for x in range(480)]
    while todo:
        x, y = todo.pop()
        if (x, y) in seen or not (0 <= x < 480 and 0 <= y < 118) or (p[x, y][3] and p[x, y] not in hill):
            continue
        seen.add((x, y))
        todo += [(x + a, y + b) for a in (-1, 0, 1) for b in (-1, 0, 1)]
    for q in seen:
        p[q] = (0, 0, 0, 0)
    done = set()  # single leftover pixels of the old ridge
    for y in range(118):
        for x in range(480):
            if (x, y) in done or not p[x, y][3]:
                continue
            part, todo = {(x, y)}, [(x, y)]
            while todo:
                u, v = todo.pop()
                for a in (-1, 0, 1):
                    for b in (-1, 0, 1):
                        t = (u + a, v + b)
                        if t not in part and 0 <= t[0] < 480 and 0 <= t[1] < 180 and p[t][3]:
                            part.add(t)
                            todo.append(t)
            done |= part
            if len(part) < 40:
                for t in part:
                    p[t] = (0, 0, 0, 0)
    return im


def outdoors(w, h, x, floor, up, light, sun=None):
    """x: left column of the 480 wide scene. floor: row where the stage starts. up: rows the peak stands under the top
    edge. light: the pool on the floor (centre x, centre y, radius x, radius y)."""
    c = Image.new("RGBA", (480, h))
    px = c.load()
    for r in range(h):
        for q in range(480):
            v = min(4.99, 1 + r / floor * 3.6)
            k = int(v)
            px[q, r] = (*SKY[k + (v - k > 0.25 + BAYER[r % 4 * 4 + q % 4] / 32)], 255)
    if sun:
        paste(c, *sun)
    paste(c, load(SCENE / "mountains-dusk.png"), 0, up - 35)
    paste(c, village(), 0, floor - 95)
    boards = load(ASSETS / "evening/floor-team.png")
    t = ImageChops.multiply(boards.convert("RGB"), Image.new("RGB", boards.size, FLOOR)).convert("RGBA")
    t.putalpha(boards.getchannel("A"))
    lit = load(ASSETS / "evening/floor-day.png")
    mask = Image.new("L", lit.size)
    m, alpha = mask.load(), lit.getchannel("A").load()
    cx, cy, rx, ry = light
    for r in range(238, 300):
        for q in range(480):
            d = ((q - cx - x) / rx) ** 2 + ((r - 238 + floor - cy) / ry) ** 2
            if alpha[q, r] and d < 1 - 0.35 * (BAYER[r % 4 * 4 + q % 4] / 16):
                m[q, r] = 255
    lit.putalpha(mask)
    t.alpha_composite(lit)
    paste(c, t, 0, floor - 238)
    return c.crop((x, 0, x + w, h))


def add_one():
    return outdoors(230, 96, 218, 62, up=5, light=(115, 85, 54, 11))


def add_many():
    return outdoors(230, 96, 218, 62, up=5, light=(115, 84, 108, 14))


def brief():
    """The podium and the conductor only: the app places the team's musicians."""
    b = outdoors(230, 84, 247, 52, up=3, light=(90, 72, 96, 16))
    bottom(b, load(ASSETS / "setup-stage/props/podium.png"), 180, 84)
    bottom(b, load(ASSETS / "setup-stage/conductor/open-score-8.png").transpose(Image.Transpose.FLIP_LEFT_RIGHT), 180, 64)
    return b


def ok():
    b = outdoors(220, 70, 226, 44, up=2, light=(112, 58, 70, 12))
    bottom(b, load(ASSETS / "musicians/violin/playing-0.png"), 88, 62)
    bottom(b, load(ASSETS / "musicians/reviewer/playing-0.png"), 134, 62)
    return b


def whats_new():
    sun = load(ASSETS / "evening/sun-0.png")
    b = outdoors(280, 116, 190, 80, up=14, light=(140, 100, 130, 18), sun=(sun, 210, -14))
    pull = load(ASSETS / "evening/pull-0.png")
    pull = pull.crop(pull.getbbox())
    px, py = 208, 112 - pull.height
    top = [q for q in range(pull.width) if pull.getpixel((q, 0))[3] > 0]
    paste(b, load(ASSETS / "evening/rope.png").crop((0, 0, 2, py + 2)), px + top[len(top) // 2] - 1, 0)
    paste(b, pull, px, py)
    bottom(b, load(ASSETS / "evening/cat-0.png"), 70, 112)
    return b


def backstage():
    """The lit backstage with its lamp repeated lower, beside the players."""
    q = load(ASSETS / "setup-stage/backstage-lit.png")
    q.paste(q.crop((428, 124, 530, 236)), (428, 176))
    return q


def improve():
    b = backstage().crop((280, 198, 560, 352))
    bottom(b, load(ASSETS / "musicians/violin/playing-0.png"), 96, 122)
    bottom(b, load(ASSETS / "musicians/reviewer/playing-0.png"), 138, 128)
    return b.crop((0, 22, 280, 130))


def none():
    b = backstage().crop((320, 268, 540, 338))
    bottom(b, load(ASSETS / "evening/cat-asleep.png"), 96, 54)
    return b


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    for name, draw in {"add-one": add_one, "add-many": add_many, "brief": brief, "improve": improve, "none": none,
                       "ok": ok, "whats-new": whats_new}.items():
        draw().save(OUT / f"{name}.png", optimize=True)
