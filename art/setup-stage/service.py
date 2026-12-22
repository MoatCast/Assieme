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

from PIL import Image, ImageOps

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


def opacity_for(w, h, lit_x, lit_y, clear_from=0.6, text_edge=None, bottom=None, top=None):
    """Clear around the lit corner, faint towards the text (left) and the top and bottom edges.
    With text_edge (art px), the scene stays faint up to the text column's right edge, then clears fast."""
    def f(x, y):
        if text_edge is None:
            side = 0.22 + 0.78 * smooth(0.2 * w, clear_from * w, x)  # the room stays faint behind the text
        else:  # a long ramp across the text column; veil() keeps it quiet there
            side = 0.35 + 0.65 * smooth(0.05 * w, text_edge + 45, x)
        edges = 0.5 + 0.5 * smooth(0, 0.12 * h, y) * smooth(h, 0.88 * h, y)
        if bottom:  # the front of the floor fades out instead of ending in a hard line
            edges *= smooth(bottom[1], bottom[0], y)
        if top:     # the window's top bar stays on plain ground
            edges *= smooth(top[0], top[1], y)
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


# scene: (lights dim 0-1 on the scene, layers: (path under setup-stage, feet x, feet y in 1x art px[, scale]))
FLOOR_Y = 318  # feet on the lit floor pool (1x art px)
LIT_X = 430    # centre of the work-light pool
WALL_Y = 272   # where the backstage floor meets the back wall
SCENES = {
    "0a": (1.0, [("props/board-lit.png", 422, FLOOR_Y), ("final/stagehand/throw-switches-0.png", 352, FLOOR_Y)]),
    "0a-longer": (1.0, [("props/board-lit.png", 422, FLOOR_Y), ("final/stagehand/check-watch-4.png", 352, FLOOR_Y)]),
    "0b": (0.7, [("props/board-dark.png", 422, FLOOR_Y), ("final/stagehand/idle-0.png", 348, FLOOR_Y)]),
    "0b-failed": (0.7, [("props/board-dark.png", 422, FLOOR_Y), ("final/stagehand/shrug-2.png", 348, FLOOR_Y)]),
    # the stage door is set into the back wall, a head taller than the stagehand; the crates match the one he lifts
    "0c": (1.0, [("props/stage-door.png", 316, WALL_Y, 3), ("props/crate.png", 424, FLOOR_Y + 2, 1),
                 ("props/crate.png", 424, FLOOR_Y - 27, 1), ("final/stagehand/lift-crate-0.png", 384, FLOOR_Y)]),
}


def compose(scene):
    dim, layers = SCENES[scene]
    art = Image.open(os.path.join(HERE, "backdrop", "backstage-big.png")).convert("RGBA")
    for path, x, y, *scale in layers:
        place(art, Image.open(os.path.join(HERE, path)).convert("RGBA"), x, y, *scale)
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
# Everyone who plays faces the podium from its left. Figures stay out of the fade (x >= 376, window x >= 880), and on
# the sheet frames (2a, 2b, 2c) the one who changes stands right of the sheet (x >= 420, window x >= 970).
FRONT, BACK = 344, 312   # feet lines: the front of the stage and a row further back
PODIUM_AT = (524, 328)   # the podium's feet (bottom centre)
PODIUM = (522, 304)      # the conductor's feet on the podium
P = "prop"
WAITING = ("codex", "wait-0", 392, BACK, 0.75)   # Codex is installed but not signed in on every step-2 frame
STAND = (P, "stand@1", 508, PODIUM[1])           # a music stand on the empty podium (step 2), so it reads as a podium


def on_podium(layer):
    """The conductor and the stand stand on the podium, so they draw after it whatever their feet line."""
    return layer[0] == "conductor" or layer[1].startswith("stand")


STAGE = {
    "2": ("work", [STAND, (P, "mark", 448, FRONT + 1), ("claude-code", "stand-case", 448, FRONT), WAITING]),
    "2a": ("work", [STAND, ("gemini-cli", "wait-0", 412, BACK, 0.6), ("opencode", "wait-0", 456, BACK, 0.6),
                    ("claude-code", "step-forward-4", 500, FRONT)]),
    "2b": ("work", [STAND, WAITING, ("claude-code", "tune-2", 448, FRONT), (P, "case-small", 482, FRONT + 1)]),
    "2b-installing": ("work", [STAND, WAITING, ("claude-code", "open-case-8", 452, FRONT)]),
    "2b-cancelled": ("work", [STAND, WAITING, ("claude-code", "close-case-8", 452, FRONT)]),
    "2b-timed-out": ("work", [STAND, WAITING, ("claude-code", "check-watch-4", 448, FRONT)]),
    "2b-not-in-plan": ("work", [STAND, WAITING, ("claude-code", "turn-away-1", 448, FRONT)]),
    "2c": ("work", [STAND, WAITING, ("claude-code", "sit-case", 448, FRONT)]),
    # 3: the stagehand brings chairs on; the first one is set, the found players wait beside it
    "3": ("work", [(P, "chair", 450, BACK + 2), ("codex", "wait-0", 480, BACK, 0.8),
                   ("claude-code", "wait-0", 524, FRONT, 0.8), ("stagehand", "carry-chairs-3", 392, FRONT)]),
    # 6: the two imported agents' chairs, each player standing beside theirs, facing the podium
    "6": ("work", [(P, "chair", 436, FRONT + 2), (P, "chair", 516, FRONT + 2),
                   ("claude-code", "wait-0", 396, FRONT), ("codex", "wait-0", 476, FRONT)]),
    "4": ("spot-wide", [("conductor", "open-score-8|flip", *PODIUM)]),
    # 4d: he crouches towards the stack, which sits by the podium under his hand
    "4d": ("spot-wide", [(P, "score-stack", 474, FRONT - 8), ("conductor", "pick-score-8|flip", *PODIUM)]),
    "5e": ("spot-wide", [("conductor", "turn-page-15|flip", *PODIUM)]),
    # 8a: the draft was closed at Task, before any seats: the stagehand uncovers the podium
    "8a": ("half", [("stagehand", "uncover-3", 470, FRONT)], {"podium": "podium-covered"}),
}


def chairs(n):
    """n chairs in two rows facing the podium, the back row running left into the dark."""
    back = [(P, "chair", 484 - 40 * i, BACK - 6) for i in range((n + 1) // 2)]
    front = [(P, "chair", 464 - 40 * i, FRONT + 2) for i in range(n // 2)]
    return back + front


# 6b: blocked by herdr: the kept agents' chairs stand empty, two players wait by the wing on the right, facing them
BLOCKED = [("codex", "wait-0|flip", 520, FRONT, 0.75), ("claude-code", "wait-0|flip", 552, FRONT, 0.75)]
STAGE["6b"] = ("work", chairs(9) + BLOCKED)
STAGE["6b-choose"] = ("work", chairs(8) + BLOCKED)
# Team and start (5 family), 1b and 8b: the stage replaces the right column. Their text column is wider, so the fade
# runs further right (third element: options). Seated players are the band's own sprites, one per agent, facing the
# podium; a blocked agent's seat is an empty chair with its case (spec decision 6).
B = "band"
TEAM_EDGE = {"text_edge": 362, "top": (96, 136)}  # the rules line at the top right stays on plain ground
CONDUCTOR = ("conductor", "score-open|flip", *PODIUM)  # the art faces right, the band sits to his left
DUO = [(B, "violin/resting", 420, BACK), (B, "reviewer/resting", 462, FRONT)]   # builder and reviewer
STAGE.update({
    "5": ("full", DUO + [CONDUCTOR], TEAM_EDGE),
    "5c": ("full", [(B, "violin/resting", 392, FRONT), (B, "reviewer/resting", 436, FRONT),
                    (B, "timpani/resting", 486, FRONT), CONDUCTOR], TEAM_EDGE),
    "5-docker": ("full", [(B, "violin/resting", 420, BACK), (P, "chair", 462, FRONT + 2),
                          (P, "case-small@1", 474, FRONT + 1), CONDUCTOR], TEAM_EDGE),
    "5d": ("full", [(B, "violin/resting", 392, BACK - 4), (B, "cello/resting", 440, BACK - 4),
                    (P, "chair", 416, FRONT + 2), (P, "case-small@1", 428, FRONT + 1),
                    (B, "timpani/resting", 490, FRONT), CONDUCTOR], TEAM_EDGE),
    "5-imported": ("half", [("conductor", "score-shut|flip", *PODIUM)] + [None], TEAM_EDGE),
    # 8b: keeping the draft: the stagehand covers the two seats with dust sheets
    "8b": ("half", [(P, "dust-sheet", 420, BACK + 2), (P, "chair", 462, FRONT + 2),
                    ("stagehand", "uncover-1|flip", 498, FRONT)], TEAM_EDGE),
    # 1b: one scene for the three points: a player kept moving, two passing a note, one raising a question
    "1b": ("full", [(B, "violin/playing-2", 380, BACK), (B, "cello/resting", 424, BACK), (B, "flute/resting", 452, BACK + 4),
                    (B, "reviewer/needs-you", 440, FRONT), CONDUCTOR], {"text_edge": 318}),
})
STAGE["5-imported"] = ("half", [("conductor", "score-shut|flip", *PODIUM)] + chairs(9), TEAM_EDGE)  # nine empty seats
SHIFT = 56       # art px the stage sits right of right-aligned: the curtain is a sliver and the lit floor clears the text
TEXT_EDGE = 328  # art px under the right edge of the frames' text columns (window x ~720)
STAGE_LIT = (440, 290)   # where the fade keeps the stage clearest
FLOOR_FRONT = (330, 358)  # art rows over which the front of the floor fades out
TOP_BAR = (26, 60)       # art rows: plain ground under the window's top bar, then the stage fades in


def compose_stage(scene, height=WIN[1]):
    import still
    lights, layers, *opts = STAGE[scene]
    text_edge = (opts[0] if opts else {}).get("text_edge", TEXT_EDGE)
    podium = (opts[0] if opts else {}).get("podium", "podium")
    art = Image.open(os.path.join(HERE, "backdrop", "stage-big.png")).convert("RGBA")
    for layer in layers:  # floor marks first, flat on the boards
        if layer[1] == "mark":
            m = still.sprite(P, "mark")
            m = m.crop(m.getbbox())
            m = still.dim(m.resize((m.width, max(1, m.height // 2)), Image.NEAREST), 0.55)
            place(art, m, layer[2], layer[3], scale=1)
    rest = [l for l in layers if l[1] != "mark"] + [(P, podium, *PODIUM_AT)]
    # back to front by feet line; the conductor stands on the podium, so after it
    for layer in sorted(rest, key=lambda l: (on_podium(l), l[3])):
        who, name, x, y = layer[:4]
        flip = name.endswith("|flip")
        one = "@1" in name  # drawn at the floor's own scale
        name = name.replace("@1", "")
        s = still.sprite(who, name.removesuffix("|flip"))
        s = ImageOps.mirror(s) if flip else s
        s = still.dim(s, layer[4]) if len(layer) > 4 else s
        place(art, s, x, y, scale=1 if name.startswith("podium") or one else SPRITE)
    art = veil(still.light(art, lights), text_edge)
    art = dither_fade(art, opacity_for(art.width, art.height, *STAGE_LIT, text_edge=text_edge,
                                       bottom=FLOOR_FRONT, top=(opts[0] if opts else {}).get("top", TOP_BAR)), GROUND)
    art = art.crop((0, 0, art.width - SHIFT, art.height))
    big = art.resize((art.width * SCALE, art.height * SCALE), Image.NEAREST)
    win = Image.new("RGBA", (WIN[0], height), GROUND + (255,))  # taller frames: the stage stays at the top
    win.alpha_composite(big, (WIN[0] - big.width, 0))
    return win


# 1b: one stage split down the middle. Left, without Assieme: the same four players stopped, sheet music piling up,
# no conductor, the light down. Right, with Assieme: playing, one raising a question, the conductor on the podium.
# The whole stage is shown (no shift, no text veil); the title and the two captions sit above it on plain ground.
SPLIT_LEFT = [(B, "violin/stopped", 64, BACK), (B, "cello/stopped", 124, BACK), (B, "flute/stopped", 184, BACK),
              (B, "reviewer/stopped", 112, FRONT), (P, "score-stack", 176, FRONT + 2), (P, "score-stack", 222, FRONT - 6),
              (P, "score-stack", 40, FRONT)]
SPLIT_RIGHT = [(B, "violin/playing-2", 356, BACK), (B, "cello/playing-2", 412, BACK), (B, "flute/playing-2", 462, BACK),
               (B, "reviewer/needs-you", 396, FRONT), CONDUCTOR]
SPLIT_SEAM = (292, 336)   # art px over which the left half's dimming gives way to the lit right half
SPLIT_TOP = (176, 216)    # plain ground above this (window y ~350), then the stage fades in


def compose_split():
    import still
    art = Image.open(os.path.join(HERE, "backdrop", "stage-big.png")).convert("RGBA")
    layers = SPLIT_LEFT + SPLIT_RIGHT + [(P, "podium", *PODIUM_AT)]
    for layer in sorted(layers, key=lambda l: (l[0] == "conductor", l[3])):
        who, name, x, y = layer[:4]
        s = still.sprite(who, name.removesuffix("|flip"))
        place(art, ImageOps.mirror(s) if name.endswith("|flip") else s, x, y, scale=1 if name == "podium" else SPRITE)
    mask = Image.new("L", art.size)  # the left half with the light down
    for x in range(art.width):
        mask.paste(int(255 * 0.45 * (1 - smooth(*SPLIT_SEAM, x))), (x, 0, x + 1, art.height))
    art = Image.composite(Image.new("RGBA", art.size, GROUND + (255,)), art, mask)

    def opacity(x, y):
        return smooth(0, 24, x) * smooth(*SPLIT_TOP, y) * smooth(FLOOR_FRONT[1], FLOOR_FRONT[0], y)
    art = dither_fade(art, opacity, GROUND)
    big = art.resize((art.width * SCALE, art.height * SCALE), Image.NEAREST)
    win = Image.new("RGBA", WIN, GROUND + (255,))
    win.alpha_composite(big, (WIN[0] - big.width, 0))
    return win


if __name__ == "__main__":
    out = os.path.join(HERE, "stills")
    for name in sys.argv[1:] or [*SCENES, *STAGE]:
        if name in SCENES:
            compose(name).convert("RGB").save(os.path.join(out, f"service-{name}.png"))
        else:
            compose_stage(name).convert("RGB").save(os.path.join(out, f"window-{name}.png"))
    if not sys.argv[1:]:  # the taller frames: 4b (917 px) reuses 4, 6b choose agents is 938 px
        compose_stage("4", 917).convert("RGB").save(os.path.join(out, "window-4-917.png"))
        compose_stage("6b-choose", 938).convert("RGB").save(os.path.join(out, "window-6b-choose.png"))
        compose_split().convert("RGB").save(os.path.join(out, "window-1b-split.png"))
        print(name)
