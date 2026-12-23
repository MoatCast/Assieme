"""Copy the setup stage into the app: pre-faded backdrops, the frames SetupStage plays, and each frame's box.

python3 art/setup-stage/app_export.py   -> app/src/assets/setup-stage/ and app/src/setupScene.gen.json

The backdrops are faded exactly as service.py fades the Paper stills (lights, veil, dither into --color-ground) but
without figures: the app draws the figures on top, so they can arrive, blink and play. Figures stand right of the
text column (x >= 376), where the fade is all but clear, so drawing them unfaded matches the stills.
"""
import json
import os
import re
import shutil
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import service  # noqa: E402
import still  # noqa: E402

ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
OUT = os.path.join(ROOT, "app", "src", "assets", "setup-stage")
GEN = os.path.join(ROOT, "app", "src", "setupScene.gen.json")
STAGE_LIGHTS = ["work", "spot-wide", "full", "half"]
EDGES = {"task": service.TEXT_EDGE, "team": 362}
# Drawn, but no scene shows them (setupScene.ts), so the app doesn't ship them.
UNUSED = re.compile(r"stage-(full-task|work-team)|conductor/baton-raised|[\w-]+/(kneel-open|sit-idle-\d|tune)"
                    r"|props/(case-large|chair-folded|folder|mark|score|sheet-folded|work-light)"
                    r"|stagehand/(at-board|crate|hold-sheet|set-chair-\d|carry-chairs)")


def stage_backdrop(lights, edge):
    art = Image.open(os.path.join(HERE, "backdrop", "stage-big.png")).convert("RGBA")
    top = (96, 136) if edge == 362 else service.TOP_BAR
    art = service.veil(still.light(art, lights), edge)
    art = service.dither_fade(art, service.opacity_for(art.width, art.height, *service.STAGE_LIT, text_edge=edge,
                                                       bottom=service.FLOOR_FRONT, top=top), service.GROUND)
    return art.crop((0, 0, art.width - service.SHIFT, art.height))


def backstage_backdrop(dim):
    art = Image.open(os.path.join(HERE, "backdrop", "backstage-big.png")).convert("RGBA")
    if dim < 1:
        art = Image.blend(art, Image.new("RGBA", art.size, service.GROUND + (255,)), 1 - dim)
    return service.dither_fade(art, service.opacity_for(art.width, art.height, service.LIT_X, service.FLOOR_Y - 30),
                               service.GROUND)


def flat_mark():
    """A floor mark lying flat: cropped to its pixels and every other row kept, as service.compose_stage draws it, so
    its pixels stay square (squashing it in CSS made them half as tall as wide)."""
    m = Image.open(os.path.join(HERE, "props", "mark.png")).convert("RGBA")
    m = m.crop(m.getbbox())
    return m.resize((m.width, max(1, m.height // 2)), Image.NEAREST)


REFERENCE = ("stand-case", "stand")  # the standing pose that fixes a character's body x


def anchor_frames(boxes):
    """Append each frame's x anchor. A character drawn in place keeps its body at one canvas x in every pose, so one
    anchor serves all its poses: the centre of its standing pose's box (placements keep their old centre). Anything
    without a standing pose (the conductor, props) takes the centre of its animation's union box."""
    ref = {"conductor": still.CONDUCTOR_X}
    for k, b in boxes.items():
        who, _, name = k.partition("/")
        if name in REFERENCE and who not in ref and who != "props":  # props/stand is the music stand, not a pose
            ref[who] = (b[2] + b[4]) / 2
    stems = {}
    for k, b in boxes.items():
        stems.setdefault(re.sub(r"-\d+$", "", k), []).append(b)
    for k, b in boxes.items():
        group = stems[re.sub(r"-\d+$", "", k)]
        b.append(ref.get(k.split("/")[0], (min(g[2] for g in group) + max(g[4] for g in group)) / 2))


def main():
    if os.path.isdir(OUT):
        shutil.rmtree(OUT)
    os.makedirs(OUT)
    boxes = {}
    for lights in STAGE_LIGHTS:
        for name, edge in EDGES.items():
            if UNUSED.fullmatch(f"stage-{lights}-{name}"):
                continue
            stage_backdrop(lights, edge).save(os.path.join(OUT, f"stage-{lights}-{name}.png"))
    for dim, name in ((1.0, "lit"), (0.7, "dark")):
        backstage_backdrop(dim).save(os.path.join(OUT, f"backstage-{name}.png"))
    for who in sorted(os.listdir(os.path.join(HERE, "final"))):
        src = os.path.join(HERE, "final", who)
        if who == "rejected" or not os.path.isdir(src):
            continue
        os.makedirs(os.path.join(OUT, who))
        for f in sorted(os.listdir(src)):
            if not f.endswith(".png") or UNUSED.fullmatch(f"{who}/{f[:-4]}"):
                continue
            im = still.sprite(who, f[:-4])
            im.save(os.path.join(OUT, who, f))
            boxes[f"{who}/{f[:-4]}"] = [*im.size, *im.getbbox()]
    os.makedirs(os.path.join(OUT, "props"))
    for f in sorted(os.listdir(os.path.join(HERE, "props"))):
        if UNUSED.fullmatch(f"props/{f[:-4]}"):
            continue
        im = Image.open(os.path.join(HERE, "props", f)).convert("RGBA")
        im.save(os.path.join(OUT, "props", f))
        boxes[f"props/{f[:-4]}"] = [*im.size, *im.getbbox()]
    mark = flat_mark()
    mark.save(os.path.join(OUT, "props", "mark-flat.png"))
    boxes["props/mark-flat"] = [*mark.size, *mark.getbbox()]
    band = os.path.join(ROOT, "app", "src", "assets", "musicians")
    for inst in sorted(os.listdir(band)):
        p = os.path.join(band, inst, "resting.png")
        if os.path.exists(p):
            im = Image.open(p).convert("RGBA")
            boxes[f"band/{inst}"] = [*im.size, *im.getbbox()]
    anchor_frames(boxes)
    with open(GEN, "w") as fh:
        json.dump({"note": "Written by art/setup-stage/app_export.py: [w, h, left, top, right, bottom, anchorX] per frame.",
                   "boxes": boxes}, fh, separators=(",", ":"))
        fh.write("\n")


if __name__ == "__main__":
    main()
