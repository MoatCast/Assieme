"""Full-window backstage for the service screens (0a, 0b, 0c and their variants).

python3 art/setup-stage/service.py   -> stills/service-<scene>.png, 1280 x 800

The big backstage (backdrop/backstage-big.png, 632 x 400) is drawn at 2x and fills the window
(1264 x 800, right-aligned; the 16 px left of it are faded ground anyway). The room fades into the
window ground with an ordered dither (Overmind's pixel falloff) but never fully: behind the text
column on the left it stays faintly visible, and the stagehand's work-light pool on the right stays
clear. The stagehand and props are
composited at 1x before the fade, so they fade with the scene.
"""
import os
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
GROUND = (0x17, 0x13, 0x0F)  # --color-ground
WIN = (1280, 800)
SCALE = 2
SPRITE = 2  # the stagehand and props are drawn at 2x inside the room: at 1x he is half the height of the work lamp
BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]


def dither_fade(im, opacity, ground):
    """Keep a pixel where opacity(x, y) beats the 4x4 Bayer threshold; elsewhere paint the ground."""
    out = im.convert("RGBA").copy()
    px = out.load()
    for y in range(out.height):
        for x in range(out.width):
            if opacity(x, y) * 16 <= BAYER[y % 4][x % 4]:
                px[x, y] = ground + (255,)
    return out


def smooth(a, b, v):
    """0 at a, 1 at b, eased between."""
    t = max(0.0, min(1.0, (v - a) / (b - a)))
    return t * t * (3 - 2 * t)


def opacity_for(w, h, lit_x, lit_y):
    """Clear around the lit corner, gone towards the text (left) and the top and bottom edges."""
    def f(x, y):
        side = 0.22 + 0.78 * smooth(0.05 * w, 0.6 * w, x)    # the room stays faint behind the text
        edges = 0.5 + 0.5 * smooth(0, 0.12 * h, y) * smooth(h, 0.88 * h, y)
        dx, dy = (x - lit_x) / (0.42 * w), (y - lit_y) / (0.7 * h)
        pool = 1 - smooth(0.6, 1.25, (dx * dx + dy * dy) ** 0.5)  # the work-light pool stays clearest
        return max(0.0, min(1.0, side * edges * (0.55 + 0.45 * pool)))
    return f


def place(base, sprite, x, y):
    sprite = sprite.resize((sprite.width * SPRITE, sprite.height * SPRITE), Image.NEAREST)
    l, t, r, b = sprite.getbbox()
    base.alpha_composite(sprite, (x - (l + r) // 2, y - b))


# scene: (lights dim 0-1 on the scene, layers: (path under setup-stage, feet x, feet y in 1x art px))
FLOOR_Y = 318  # feet on the lit floor pool (1x art px)
LIT_X = 430    # centre of the work-light pool
SCENES = {
    "0a": (1.0, [("props/board-lit.png", 422, FLOOR_Y), ("final/stagehand/throw-switches-0.png", 362, FLOOR_Y)]),
    "0a-longer": (1.0, [("props/board-lit.png", 422, FLOOR_Y), ("final/stagehand/check-watch-4.png", 362, FLOOR_Y)]),
    "0b": (0.7, [("props/board-dark.png", 422, FLOOR_Y), ("final/stagehand/idle-0.png", 358, FLOOR_Y)]),
    "0b-failed": (0.7, [("props/board-dark.png", 422, FLOOR_Y), ("final/stagehand/shrug-2.png", 358, FLOOR_Y)]),
    # the stage door stands against the back wall, behind the stagehand
    "0c": (1.0, [("props/stage-door.png", 318, FLOOR_Y - 30), ("props/crate.png", 436, FLOOR_Y + 2),
                 ("props/crate.png", 436, FLOOR_Y - 46), ("final/stagehand/lift-crate-0.png", 376, FLOOR_Y)]),
}


def compose(scene):
    dim, layers = SCENES[scene]
    art = Image.open(os.path.join(HERE, "backdrop", "backstage-big.png")).convert("RGBA")
    for path, x, y in layers:
        place(art, Image.open(os.path.join(HERE, path)).convert("RGBA"), x, y)
    if dim < 1:
        art = Image.blend(art, Image.new("RGBA", art.size, GROUND + (255,)), 1 - dim)
    art = dither_fade(art, opacity_for(art.width, art.height, LIT_X, FLOOR_Y - 30), GROUND)
    big = art.resize((art.width * SCALE, art.height * SCALE), Image.NEAREST)
    win = Image.new("RGBA", WIN, GROUND + (255,))
    win.alpha_composite(big, (WIN[0] - big.width, (WIN[1] - big.height) // 2))
    return win


if __name__ == "__main__":
    out = os.path.join(HERE, "stills")
    for name in sys.argv[1:] or SCENES:
        compose(name).convert("RGB").save(os.path.join(out, f"service-{name}.png"))
        print("service", name)
