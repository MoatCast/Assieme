"""Every Setup stage moment as data for the UI rebuild.

python3 art/setup-stage/manifest.py   -> manifest.json (paths relative to art/setup-stage)

Built from the same scene tables the stills are rendered from, so the positions cannot drift:
service.SCENES (backstage, full window), service.STAGE (stage, full window) and, for the Team and start
moments that have no stage in Paper yet, still.SCENES on the old 206 x 167 stage crop.
A layer's x and y are its feet (bottom centre) in its backdrop's 1x art px.
"""
import glob
import json
import os
import re

import service
import still

HERE = os.path.dirname(os.path.abspath(__file__))
FPS = 8
KIND = {  # motion -> how it plays (fetch_anims.py and handmade.py made them)
    "walk": "cycle", "carry-chairs": "cycle",
    "tune": "loop", "check-watch": "loop", "wait": "loop", "sit-idle": "loop", "idle": "loop",
    "throw-switches": "loop", "lift-crate": "loop",
    "open-case": "once", "close-case": "once", "turn-away": "once", "step-forward": "once", "shrug": "once",
    "set-chair": "once", "uncover": "once", "open-score": "once", "turn-page": "once", "pick-score": "once",
    "downbeat": "once",
}
# Setup frame -> {variant: scene name}; the scene name is the still / window render it matches.
MOMENTS = {
    "0a": {"working": "0a", "longer": "0a-longer"}, "0b": {"stopped": "0b", "failed": "0b-failed"}, "0c": {"default": "0c"},
    "2": {"default": "2"}, "2a": {"default": "2a"},
    "2b": {"signing-in": "2b", "installing": "2b-installing", "cancelled": "2b-cancelled",
           "timed-out": "2b-timed-out", "not-in-plan": "2b-not-in-plan"},
    "2c": {"default": "2c"}, "3": {"default": "3"}, "4": {"default": "4"}, "4d": {"default": "4d"},
    "5": {"default": "5", "seat-changed": "5-blink"}, "5b": {"default": "5b"}, "5d": {"default": "5d"},
    "5e": {"default": "5e"}, "6": {"default": "6"}, "6b": {"default": "6b"}, "8a": {"default": "8a"},
    "8b": {"default": "8b"}, "start": {"default": "start"},
}
SAME_AS = {"4b": "4", "4c": "4", "5a": "5", "5c": "5", "5f": "5", "6b-choose": "6b"}


def rel(path):
    return os.path.relpath(path, HERE)


def frames_of(who, motion):
    ps = [p for p in glob.glob(os.path.join(HERE, "final", who, f"{motion}-*.png"))
          if re.search(rf"/{re.escape(motion)}-\d+\.png$", p)]
    return [rel(p) for p in sorted(ps, key=lambda p: int(re.findall(r"(\d+)\.png$", p)[0]))]


def layer(who, name, x, y, dim=None, sprite_scale=None):
    out = {}
    if who == "prop":
        out = {"prop": name, "frames": [rel(os.path.join(HERE, "props", f"{name}.png"))]}
    elif who == "band":
        inst, state = name.split("/")
        out = {"who": "band", "seat": inst, "kind": "pose",
               "frames": [rel(os.path.join(still.BAND, inst, f"{state}.png"))]}
    else:
        flip = name.endswith("|flip")
        name = name.removesuffix("|flip")
        m = re.fullmatch(r"(.+)-(\d+)", name)
        if m:
            motion = m.group(1)
            out = {"who": who, "motion": motion, "kind": KIND[motion], "fps": FPS,
                   "hold": rel(os.path.join(HERE, "final", who, f"{name}.png")), "frames": frames_of(who, motion)}
        else:
            out = {"who": who, "pose": name, "kind": "pose", "frames": [rel(os.path.join(HERE, "final", who, f"{name}.png"))]}
        if flip:
            out["flip"] = True
    out.update(x=x, y=y)
    if dim is not None:
        out["dim"] = dim
    if sprite_scale is not None:
        out["sprite_scale"] = sprite_scale
    return out


def variant(scene):
    if scene in service.SCENES:
        dim, layers = service.SCENES[scene]
        ls = []
        for path, x, y in layers:
            kind, rest = path.split("/", 1)
            if kind == "props":
                ls.append(layer("prop", rest.removesuffix(".png"), x, y))
            else:
                who, name = rest.split("/")
                ls.append(layer(who, name.removesuffix(".png"), x, y))
        return {"backdrop": "backstage", "lights": [{"state": "work-light", "dim": dim}], "layers": ls}
    if scene in service.STAGE:
        lights, layers = service.STAGE[scene]
        ls = [layer("prop", "podium", *service.PODIUM_AT, sprite_scale=1)]
        for l in layers:
            if l[1] == "mark":  # flat tape on the floor, at the backdrop's own scale
                ls.append(dict(layer("prop", "mark", l[2], l[3], dim=0.55, sprite_scale=1), flat=True))
            else:
                ls.append(layer(*l))
        return {"backdrop": "stage", "lights": [{"state": lights}], "layers": ls}
    backdrop, lights, layers = still.SCENES[scene]
    ls = [layer(*l, sprite_scale=1) for l in layers]
    if scene == "5-blink":  # the changed seat's light blinks
        ls.append({"seat": "reviewer", "light": "blink", "ms": 400})
    return {"backdrop": "stage-crop", "lights": [{"state": lights}], "layers": ls}


def seats():
    """Twelve seats on the stage crop, as still.layout_check draws them (three rows of four, facing the podium)."""
    inst = ("harp", "bass", "tuba", "horn", "trumpet", "clarinet", "flute", "timpani", "cello", "violin", "reviewer", "pianist")
    return {n: [14 + (i // 4) * 12 + (i % 4) * 32, still.BACK_ROW - 8 + (i // 4) * 13] for i, n in enumerate(inst)}


def build():
    return {
        "note": __doc__.strip().splitlines()[0],
        "stage": {
            "crop1x": [0, 0, 632, 400],  # the largest backdrop; check.py keeps every layer inside it
            "window": {"size": list(service.WIN), "scale": service.SCALE},
            "backdrops": {
                "backstage": {"image": "backdrop/backstage-big.png", "size": [632, 400], "sprite_scale": service.SPRITE,
                              "align": "right", "fade": "service.opacity_for (dither) into --color-ground"},
                "stage": {"image": "backdrop/stage-big.png", "size": [632, 400], "sprite_scale": service.SPRITE,
                          "align": "right", "shift": service.SHIFT, "text_edge": service.TEXT_EDGE,
                          "fade": "service.veil + service.opacity_for(text_edge) into --color-ground",
                          "podium": {"x": service.PODIUM_AT[0], "y": service.PODIUM_AT[1]},
                          "conductor": {"x": service.PODIUM[0], "y": service.PODIUM[1]}},
                "stage-crop": {"image": "../test-2026-11-25/stage/stage-a.png", "crop": list(still.CROP), "sprite_scale": 1,
                               "note": "Team and start: no stage in Paper yet; twelve seats do not fit the full-window stage at 2x"},
            },
            "lights": "backdrop/lights.json",
            "seats": seats(),
        },
        "moments": {f: {"variants": {v: variant(s) for v, s in vs.items()}} for f, vs in MOMENTS.items()},
        "same_as": SAME_AS,
    }


if __name__ == "__main__":
    with open(os.path.join(HERE, "manifest.json"), "w") as f:
        json.dump(build(), f, indent=1)
        f.write("\n")
    print("manifest.json")
