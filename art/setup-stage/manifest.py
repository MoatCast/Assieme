"""Every Setup stage moment as data for the UI rebuild.

python3 art/setup-stage/manifest.py   -> manifest.json (paths relative to art/setup-stage)

Built from the same scene tables the stills are rendered from, so the positions cannot drift:
service.SCENES (backstage, full window), service.STAGE (stage, full window) and, for the Team and start
moments that have no stage in Paper yet, still.SCENES on the old 206 x 167 stage crop.
A layer's x and y are its feet (bottom centre) in its backdrop's 1x art px. Layers are listed in draw order
(back to front, also given as z). "hold" is the frame the moment rests on: a "once" motion plays its frames and
stays on the last one, which is the hold; with reduced motion, show the hold alone. "trim_bottom": clear that many
rows at the bottom of each frame before drawing (the conductor's frames carry a small podium of their own).
"flat": a floor mark, drawn at half its height after cropping to its pixels, under everyone.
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
    "walk": "cycle", "carry-chairs": "cycle",  # carry-chairs breathes on the spot: a stepping walk needs a PixelLab animation (P4)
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
    "5e": {"default": "5e"}, "6": {"default": "6"}, "6b": {"default": "6b", "choose-agents": "6b-choose"}, "8a": {"default": "8a"},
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
    if "@1" in name:
        name, sprite_scale = name.replace("@1", ""), 1
    if name.endswith("@half"):
        name, sprite_scale = name.removesuffix("@half"), 0.5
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
            hold = rel(os.path.join(HERE, "final", who, f"{name}.png"))
            frames = frames_of(who, motion)
            if KIND[motion] == "once":  # play up to the frame the moment rests on
                frames = frames[:frames.index(hold) + 1]
            out = {"who": who, "motion": motion, "kind": KIND[motion], "fps": FPS, "hold": hold, "frames": frames}
        else:
            out = {"who": who, "pose": name, "kind": "pose", "frames": [rel(os.path.join(HERE, "final", who, f"{name}.png"))]}
        if flip:
            out["flip"] = True
    if who == "conductor":
        out["trim_bottom"] = 2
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
        for path, x, y, *scale in layers:
            kind, rest = path.split("/", 1)
            if kind == "props":
                ls.append(layer("prop", rest.removesuffix(".png"), x, y, sprite_scale=scale[0] if scale else None))
            else:
                who, name = rest.split("/")
                ls.append(layer(who, name.removesuffix(".png"), x, y))
        return {"backdrop": "backstage", "lights": [{"dim": dim}], "layers": z(ls)}  # drawn in list order
    if scene in service.STAGE:
        lights, layers, *opts = service.STAGE[scene]
        podium = (opts[0] if opts else {}).get("podium", "podium")
        marks = [dict(layer("prop", "mark", l[2], l[3], dim=0.55, sprite_scale=1), flat=True)
                 for l in layers if l[1] == "mark"]  # flat tape on the floor, under everyone
        rest = [l for l in layers if l[1] != "mark"] + [("prop", podium, *service.PODIUM_AT)]
        rest = sorted(rest, key=lambda l: (service.on_podium(l), l[3]))  # as service.compose_stage draws them
        ls = marks + [layer(*l[:4], sprite_scale=1) if l[1].startswith("podium") else layer(*l) for l in rest]
        return {"backdrop": "stage", "lights": [{"state": lights}], "layers": z(ls)}
    backdrop, lights, layers = still.SCENES[scene]
    ls = [layer(*l, sprite_scale=1) for l in sorted(layers, key=lambda l: l[3])]  # as still.compose draws them
    if scene == "5-blink":  # the changed seat's light blinks
        ls.append({"seat": "reviewer", "light": "blink", "ms": 400})
    return {"backdrop": "stage-crop", "lights": [{"state": lights}], "layers": z(ls)}


def z(layers):
    return [dict(l, z=i) for i, l in enumerate(layers)]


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
                          "align": "right, top", "shift": service.SHIFT, "text_edge": service.TEXT_EDGE,
                          "floor_front_fade": list(service.FLOOR_FRONT), "top_bar": list(service.TOP_BAR),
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
