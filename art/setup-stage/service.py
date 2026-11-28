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


def opacity_for(w, h, lit_x, lit_y, clear_from=0.6, text_edge=None):
    """Clear around the lit corner, faint towards the text (left) and the top and bottom edges.
    With text_edge (art px), the scene stays faint up to the text column's right edge, then clears fast."""
    def f(x, y):
        if text_edge is None:
            side = 0.22 + 0.78 * smooth(0.05 * w, clear_from * w, x)  # the room stays faint behind the text
        else:  # a long ramp across the text column; veil() keeps it quiet there
            side = 0.35 + 0.65 * smooth(0.05 * w, text_edge + 45, x)
        edges = 0.5 + 0.5 * smooth(0, 0.12 * h, y) * smooth(h, 0.88 * h, y)
        dx, dy = (x - lit_x) / (0.42 * w), (y - lit_y) / (0.7 * h)
        pool = 1 - smooth(0.6, 1.25, (dx * dx + dy * dy) ** 0.5)  # the work-light pool stays clearest
        return max(0.0, min(1.0, side * edges * (0.55 + 0.45 * pool)))
    return f


def veil(im, text_edge, strength=0.6):
    """Dim the scene towards the ground behind the text column, so it stays visible but quiet."""
    mask = Image.new("L", im.size)
    for x in range(im.width):
        mask.paste(int(255 * strength * (1 - smooth(text_edge - 10, text_edge + 45, x))), (x, 0, x + 1, im.height))
    return Image.composite(Image.new("RGBA", im.size, GROUND + (255,)), im, mask)


def place(base, sprite, x, y, scale=SPRITE):
    sprite = sprite.resize((sprite.width * scale, sprite.height * scale), Image.NEAREST)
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


# The Setup frames with a stage on the right: backdrop/stage-big.png (632 x 400, the podium painted out) fills the
# window the same way. Layers are still.py's (who, frame, feet x, feet y[, dim]) in 1x art px; figures and props are
# drawn at 2x like the stagehand. "|flip" on a frame mirrors it (faces west). Floor marks lie flat under everyone, and
# the podium (props/podium.png, cut from the stage itself) stands by the curtain at the backdrop's own scale.
# Everyone who plays faces the podium from its left: the lit floor between the text and the podium is x ~345-485.
FRONT, BACK = 344, 312   # feet lines: the front of the stage and a row further back
PODIUM_AT = (524, 328)   # the podium's feet (bottom centre)
PODIUM = (522, 304)      # the conductor's feet on the podium
P = "prop"
STAGE = {
    "2": ("work", [(P, "mark", 384, FRONT + 1), (P, "mark", 446, FRONT + 1),
                   ("claude-code", "stand-case", 384, FRONT), ("codex", "wait-0", 446, FRONT, 0.8)]),
    "2a": ("work", [("gemini-cli", "wait-0", 356, BACK, 0.6), ("opencode", "wait-0", 388, BACK, 0.6),
                    ("cursor", "wait-0", 420, BACK, 0.6), ("claude-code", "step-forward-4", 456, FRONT)]),
    "2b": ("work", [(P, "mark", 452, BACK + 1), ("codex", "wait-0", 452, BACK, 0.8),
                    ("claude-code", "tune-2", 384, FRONT)]),
    "2b-installing": ("work", [(P, "mark", 452, BACK + 1), ("codex", "wait-0", 452, BACK, 0.8),
                               ("claude-code", "open-case-8", 380, FRONT)]),
    "2b-cancelled": ("work", [("codex", "wait-0", 452, BACK, 0.8), ("claude-code", "close-case-4", 384, FRONT)]),
    "2b-timed-out": ("work", [("codex", "wait-0", 452, BACK, 0.8), ("claude-code", "check-watch-4", 384, FRONT)]),
    "2b-not-in-plan": ("work", [("codex", "wait-0", 452, BACK, 0.8), ("claude-code", "turn-away-1", 378, FRONT)]),
    "2c": ("work", [("codex", "wait-0", 452, BACK, 0.8), ("claude-code", "sit-case", 384, FRONT)]),
    # 3: the stagehand brings chairs on; the first one is set, its player waits beside it
    "3": ("work", [(P, "chair", 432, BACK + 2), ("codex", "wait-0", 462, BACK, 0.8),
                   ("stagehand", "carry-chairs-3", 372, FRONT)]),
    # 6: the imported team's two chairs set out facing the podium, each player standing behind theirs
    "6": ("work", [(P, "chair", 404, FRONT + 2), (P, "chair", 458, FRONT + 2),
                   ("claude-code", "wait-0", 392, BACK), ("codex", "wait-0", 446, BACK)]),
    # 6b: blocked: the two chairs stand empty, the players wait in the shadow of the wing at the left of the light
    "6b": ("work", [(P, "chair", 428, FRONT + 2), (P, "chair", 478, FRONT + 2),
                    ("codex", "wait-0", 350, BACK, 0.7), ("claude-code", "wait-0", 372, FRONT, 0.7)]),
    "4": ("spot-wide", [("conductor", "open-score-8", *PODIUM)]),
    "4d": ("spot-wide", [(P, "score-stack", 470, FRONT), ("conductor", "pick-score-4", *PODIUM)]),
    "5e": ("spot-wide", [("conductor", "turn-page-4", *PODIUM)]),
    "8a": ("half", [(P, "dust-sheet", 420, BACK + 2), (P, "dust-sheet", 452, FRONT + 2),
                    ("stagehand", "uncover-3", 374, FRONT)]),
}
SHIFT = 56       # art px the stage sits right of right-aligned: the curtain is a sliver and the lit floor clears the text
TEXT_EDGE = 328  # art px under the right edge of the frames' text columns (window x ~720)
STAGE_LIT = (440, 290)   # where the fade keeps the stage clearest


def compose_stage(scene):
    import still
    from PIL import ImageOps
    lights, layers = STAGE[scene]
    art = Image.open(os.path.join(HERE, "backdrop", "stage-big.png")).convert("RGBA")
    for layer in layers:  # floor marks first, flat on the boards
        if layer[1] == "mark":
            m = still.sprite(P, "mark")
            m = m.crop(m.getbbox())
            m = still.dim(m.resize((m.width, max(1, m.height // 2)), Image.NEAREST), 0.55)
            place(art, m, layer[2], layer[3], scale=1)
    rest = [l for l in layers if l[1] != "mark"] + [(P, "podium", *PODIUM_AT)]
    # back to front by feet line; the conductor stands on the podium, so after it
    for layer in sorted(rest, key=lambda l: (l[0] == "conductor", l[3])):
        who, name, x, y = layer[:4]
        flip = name.endswith("|flip")
        s = still.sprite(who, name.removesuffix("|flip"))
        s = ImageOps.mirror(s) if flip else s
        s = still.dim(s, layer[4]) if len(layer) > 4 else s
        place(art, s, x, y, scale=1 if name == "podium" else SPRITE)
    art = veil(still.light(art, lights), TEXT_EDGE)
    art = dither_fade(art, opacity_for(art.width, art.height, *STAGE_LIT, text_edge=TEXT_EDGE), GROUND)
    art = art.crop((0, 0, art.width - SHIFT, art.height))
    big = art.resize((art.width * SCALE, art.height * SCALE), Image.NEAREST)
    win = Image.new("RGBA", WIN, GROUND + (255,))
    win.alpha_composite(big, (WIN[0] - big.width, (WIN[1] - big.height) // 2))
    return win


if __name__ == "__main__":
    out = os.path.join(HERE, "stills")
    for name in sys.argv[1:] or [*SCENES, *STAGE]:
        if name in SCENES:
            compose(name).convert("RGB").save(os.path.join(out, f"service-{name}.png"))
        else:
            compose_stage(name).convert("RGB").save(os.path.join(out, f"window-{name}.png"))
        print(name)
