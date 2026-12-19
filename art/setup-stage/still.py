"""Storyboard stills for the Setup frames: each frame's stage moment, composed from the hold frames.

python3 art/setup-stage/still.py            all stills -> stills/<frame>.png (2x, 412 x 334) + layout check
python3 art/setup-stage/still.py 2 3 ...    only these

The stage is a 206 x 167 crop of stage-a.png (x 214-420, y 57-224: the podium on the right, the players
and the band to its left facing it; players enter from the left edge), shown at 2x. Backstage frames use backdrop/backstage.png. Positions are feet
positions in 1x crop pixels; SCENES below is also what manifest.py turns into manifest.json.
"""
import json
import os
import sys

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
ART = os.path.dirname(HERE)
CROP = (214, 57, 420, 224)  # the podium on the right; everyone stands left of it, facing it (east)
W, H = CROP[2] - CROP[0], CROP[3] - CROP[1]
FLOOR = 136          # feet line for players standing mid-stage
BACK_ROW = 118       # feet line for the back row of seats
PODIUM = (178, 143)  # the conductor's feet on the podium
LIGHTS = json.load(open(os.path.join(HERE, "backdrop", "lights.json")))
BAND = os.path.join(ART, "band", "states", "final")


def sprite(who, name):
    if who == "prop":
        p = os.path.join(HERE, "props", f"{name}.png")
    elif who == "band":
        inst, state = name.split("/")
        p = os.path.join(BAND, inst, f"{state}.png")
    else:
        p = os.path.join(HERE, "final", who, f"{name}.png")
    im = Image.open(p).convert("RGBA")
    if who == "conductor":  # his frames carry a small podium in their bottom rows; the stage has its own
        im.paste((0, 0, 0, 0), (0, im.height - podium_rows(name), im.width, im.height))
    return im


HELD = ("score-open", "score-shut", "baton-raised")  # the held poses stand on a taller podium (rows 51-55)


# The conductor is drawn in place on the small podium in his frames (bottom row x 17-38), so one x anchor serves every
# motion and pose: that podium's centre. Anchoring each motion on its own box slid him 2-6 window px between motions.
CONDUCTOR_X = 28.0


def podium_rows(name):
    """How many bottom rows of a conductor frame are his own small podium."""
    return 5 if name in HELD else 2


# Each scene: backdrop ("stage" | "backstage"), lights, and layers (who, frame name, feet x, feet y[, dim]).
P = "prop"
SCENES = {
    "0a": ("backstage", "work", [(P, "board-lit", 44, 150), ("stagehand", "throw-switches-0", 78, 150)]),
    "0a-longer": ("backstage", "work", [(P, "board-lit", 44, 150), ("stagehand", "check-watch-4", 78, 150)]),
    "0b": ("backstage", "half", [(P, "board-dark", 44, 150), ("stagehand", "idle-0", 84, 150)]),
    "0b-failed": ("backstage", "half", [(P, "board-dark", 44, 150), ("stagehand", "shrug-2", 84, 150)]),
    "0c": ("backstage", "work", [(P, "stage-door", 180, 150), (P, "crate", 146, 152), (P, "crate", 146, 136),
                                 ("stagehand", "lift-crate-0", 104, 150)]),
    # 2: Claude Code installed and signed in (on its mark); Codex installed, not signed in (waiting on its mark).
    "2": ("stage", "work", [(P, "mark", 44, FLOOR + 2, 0.55), (P, "mark", 96, FLOOR + 2, 0.55),
                            ("claude-code", "stand-case", 44, FLOOR), ("codex", "wait-0", 96, FLOOR, 0.8)]),
    # 2a: the tools on offer wait at the left edge; the highlighted one (Claude Code) steps forward.
    "2a": ("stage", "work", [("gemini-cli", "wait-0", 6, FLOOR - 4, 0.6), ("opencode", "wait-0", 18, FLOOR - 3, 0.6),
                             ("cursor", "wait-0", 30, FLOOR - 2, 0.6), ("claude-code", "step-forward-4", 66, FLOOR)]),
    # 2b: signing in to Claude Code is tuning; installing would be open-case.
    "2b": ("stage", "work", [(P, "mark", 96, FLOOR + 2, 0.55), ("codex", "wait-0", 96, FLOOR, 0.8),
                             ("claude-code", "tune-2", 44, FLOOR)]),
    "2b-installing": ("stage", "work", [(P, "mark", 104, FLOOR + 2, 0.55), ("codex", "wait-0", 104, FLOOR, 0.8),
                                        ("claude-code", "open-case-8", 44, FLOOR)]),
    "2b-cancelled": ("stage", "work", [("codex", "wait-0", 96, FLOOR, 0.8), ("claude-code", "close-case-8", 44, FLOOR)]),
    "2b-timed-out": ("stage", "work", [("codex", "wait-0", 96, FLOOR, 0.8), ("claude-code", "check-watch-4", 44, FLOOR)]),
    "2b-not-in-plan": ("stage", "work", [("codex", "wait-0", 96, FLOOR, 0.8), ("claude-code", "turn-away-1", 36, FLOOR)]),
    "2c": ("stage", "work", [("codex", "wait-0", 96, FLOOR, 0.8), ("claude-code", "sit-case", 44, FLOOR)]),
    # 3: the stagehand carries chairs in from the left; the found agents' players wait by the first chair.
    "3": ("stage", "work", [(P, "chair", 110, FLOOR + 2), ("codex", "wait-0", 132, FLOOR),
                            ("stagehand", "carry-chairs-3", 50, FLOOR)]),
    "6": ("stage", "work", [(P, "chair", 70, FLOOR + 2), (P, "chair", 104, FLOOR + 2), (P, "chair", 138, FLOOR + 2),
                            ("claude-code", "wait-0", 40, FLOOR), ("codex", "wait-0", 18, FLOOR)]),
    # 6b: blocked: the chairs are out, the players wait by the stage door at the left edge.
    "6b": ("stage", "work", [(P, "stage-door", 14, FLOOR), (P, "chair", 96, FLOOR + 2), (P, "chair", 130, FLOOR + 2),
                             ("codex", "wait-0", 40, FLOOR, 0.75), ("claude-code", "wait-0", 58, FLOOR - 2, 0.75)]),
    "4": ("stage", "spot", [("conductor", "open-score-8", *PODIUM)]),
    "4d": ("stage", "spot", [(P, "score-stack", 150, 143), ("conductor", "pick-score-4", *PODIUM)]),
    "5e": ("stage", "spot", [("conductor", "turn-page-15", *PODIUM)]),
    "8a": ("stage", "half", [(P, "dust-sheet", 84, FLOOR + 2), (P, "dust-sheet", 116, FLOOR + 2),
                             ("stagehand", "uncover-3", 50, FLOOR)]),
    # Team and start has no stage in Paper today: these stills go on the storyboard sheet and into the manifest.
    # The band sits left of the podium in staggered rows, facing the conductor (east).
    "5": ("stage", "full", [("band", "violin/resting", 104, BACK_ROW), ("band", "reviewer/resting", 132, FLOOR),
                            ("conductor", "score-open", *PODIUM)]),
    "5-blink": ("stage", "full", [("band", "violin/resting", 104, BACK_ROW), ("band", "reviewer/resting", 132, FLOOR, 0.35),
                                  ("conductor", "score-open", *PODIUM)]),
    "5b": ("stage", "full", [("band", "violin/resting", 104, BACK_ROW), (P, "chair", 132, FLOOR + 2),
                             (P, "case-small@half", 138, FLOOR + 3), ("conductor", "score-open", *PODIUM)]),
    # 5d: reviewer is blocked on sign-in: its chair stands empty with its case (the steward is only suggested here)
    "5d": ("stage", "full", [("band", "violin/resting", 92, BACK_ROW), (P, "chair", 118, FLOOR + 2),
                             (P, "case-small@half", 124, FLOOR + 3), ("conductor", "score-open", *PODIUM)]),
    "8b": ("stage", "half", [("stagehand", "carry-chairs-5", 50, FLOOR)]),
    "start": ("stage", "full", [("band", "violin/resting", 104, BACK_ROW), ("band", "reviewer/resting", 132, FLOOR),
                                ("conductor", "downbeat-7", *PODIUM)]),
}
# Paper Setup frames that reuse another frame's still.
REUSE = {"4b": "4", "4c": "4", "6b-choose": "6b"}


def light(im, name):
    o = LIGHTS[name]
    colour = tuple(int(o["colour"][i:i + 2], 16) for i in (1, 3, 5)) + (255,)
    out = im.copy()
    if "centre" in o:  # a spot: darken everything outside a soft circle
        m = Image.new("L", im.size, int(255 * o["opacity"]))
        d = ImageDraw.Draw(m)
        (cx, cy), r = o["centre"], o["radius"]
        for k in range(o["soft"], -1, -1):  # soft edge: darker rings outward
            d.ellipse((cx - r - k, cy - r - k, cx + r + k, cy + r + k), fill=int(255 * o["opacity"] * k / o["soft"]))
        out = Image.composite(Image.new("RGBA", im.size, colour), out, m)
    elif o["opacity"]:
        out = Image.blend(out, Image.new("RGBA", im.size, colour), o["opacity"])
    if "warm" in o:
        w = o["warm"]
        out = Image.blend(out, Image.new("RGBA", im.size, tuple(int(w["colour"][i:i + 2], 16) for i in (1, 3, 5)) + (255,)), w["opacity"])
    return out


def dim(im, k):
    r, g, b, a = im.split()
    return Image.merge("RGBA", [c.point(lambda v: int(v * k)) for c in (r, g, b)] + [a])


def compose(scene):
    backdrop, lights, layers = SCENES[scene]
    if backdrop == "backstage":
        base = Image.open(os.path.join(HERE, "backdrop", "backstage.png")).convert("RGBA")
    else:
        base = Image.open(os.path.join(ART, "band", "stage", "stage-a.png")).convert("RGBA").crop(CROP)
    for layer in sorted(layers, key=lambda l: l[3]):  # back to front by feet line
        who, name, x, y = layer[:4]
        s = sprite(who, name.removesuffix("@half"))
        if name.endswith("@half"):  # props drawn for the 2x window stage, at the players' scale here
            s = s.resize((s.width // 2, s.height // 2), Image.NEAREST)
        if len(layer) > 4:
            s = dim(s, layer[4])
        l, t, r, b = s.getbbox()
        base.alpha_composite(s, (x - (l + r) // 2, y - b))
    return light(base, lights)


def layout_check():
    """Six marks with six players, and twelve seated band members with the conductor, on the 2x crop."""
    base = compose("2")
    six = Image.open(os.path.join(ART, "band", "stage", "stage-a.png")).convert("RGBA").crop(CROP)
    for i, w in enumerate(("claude-code", "codex", "gemini-cli", "opencode", "cursor", "antigravity")):
        s = sprite(w, "stand-case")
        l, t, r, b = s.getbbox()
        six.alpha_composite(s, (12 + i * 26 - (l + r) // 2, FLOOR - b))
    twelve = Image.open(os.path.join(ART, "band", "stage", "stage-a.png")).convert("RGBA").crop(CROP)
    inst = ("harp", "bass", "tuba", "horn", "trumpet", "clarinet", "flute", "timpani", "cello", "violin", "reviewer", "pianist")
    for i, n in enumerate(inst):
        s = sprite("band", f"{n}/resting")
        l, t, r, b = s.getbbox()
        row, col = divmod(i, 4)  # three rows of four, each row a little further forward and to the right
        x, y = 14 + row * 12 + col * 32, BACK_ROW - 8 + row * 13
        twelve.alpha_composite(s, (x - (l + r) // 2, y - b))
    c = sprite("conductor", "downbeat-0")
    l, t, r, b = c.getbbox()
    twelve.alpha_composite(c, (PODIUM[0] - (l + r) // 2, PODIUM[1] - b))
    sheet = Image.new("RGBA", (W * 2 + 8, H), (23, 19, 15, 255))
    sheet.paste(six, (0, 0))
    sheet.paste(twelve, (W + 8, 0))
    return sheet


if __name__ == "__main__":
    out = os.path.join(HERE, "stills")
    os.makedirs(out, exist_ok=True)
    names = sys.argv[1:] or list(SCENES)
    for n in names:
        compose(n).resize((W * 2, H * 2), Image.NEAREST).save(os.path.join(out, f"{n}.png"))
    if not sys.argv[1:]:
        sheet = layout_check()
        sheet.resize((sheet.width * 2, sheet.height * 2), Image.NEAREST).save(os.path.join(out, "layout-6-12.png"))
    print(len(names), "stills")
