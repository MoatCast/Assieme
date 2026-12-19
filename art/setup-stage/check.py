"""Check setup-stage art: frame size, palette, held props, and the manifest.

python3 art/setup-stage/check.py <png>...            frames, 40 x 52 each
python3 art/setup-stage/check.py --props <png>...    props and backdrops, any size
python3 art/setup-stage/check.py --backdrop <png>... backdrops, any size, ground and curtain colours allowed
python3 art/setup-stage/check.py --size 56x56 <png>... setup cast frames (wider case frames: checked by their anchor)
python3 art/setup-stage/check.py --manifest <json>
python3 art/setup-stage/check.py --anchors <setupScene.gen.json>\npython3 art/setup-stage/check.py --body-x <final dir>
Exits 1 and lists every failure.
"""
import json
import os
import re
import sys

from PIL import Image

import still

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
HEX = [l.strip() for l in open(os.path.join(REPO, "art/palette/assieme.hex")) if l.strip()]
PAL = [tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) for h in HEX]
# Backdrops may also use the window ground (--color-ground, which they fade into) and the stage curtain's reds.
BACKDROP_PAL = PAL + [(0x17, 0x13, 0x0F), (0x4A, 0x15, 0x19), (0x6B, 0x1F, 0x24), (0x8E, 0x2A, 0x30)]


GEN = os.path.join(REPO, "app", "src", "setupScene.gen.json")


def check_frame(path, pal, size=(40, 52), boxes=None):
    """With boxes (setupScene.gen.json's), a frame widened past size (a case reaching past the canvas) passes when the
    app anchors it with its character's other poses, so its body stays put."""
    im = Image.open(path).convert("RGBA")
    errs = []
    widened = size and boxes is not None and im.height == size[1] and im.width > size[0]
    if widened:
        who, name = os.path.basename(os.path.dirname(path)), os.path.basename(path)[:-4]
        b, ref = boxes.get(f"{who}/{name}"), boxes.get(f"{who}/stand-case") or boxes.get(f"{who}/stand")
        if not b or not ref or len(b) < 7 or b[6] != ref[6]:
            errs.append(f"widened to {im.width}x{im.height}, but not anchored with {who}'s standing pose")
    elif size and im.size != tuple(size):
        errs.append(f"size {im.width}x{im.height}, want {size[0]}x{size[1]}")
    if size and any(im.getpixel((x, 0))[3] for x in range(im.width)):
        errs.append("touches the top edge: head cut off")
    allowed = set(pal)
    for c in sorted({p[:3] for p in im.getdata() if p[3]} - allowed):
        errs.append("stray colour #%02x%02x%02x" % c)
    return errs


def held_prop_present(frames, prop_colours, min_px):
    """True when every frame shows at least min_px pixels of the prop's own colours."""
    return all(sum(1 for p in f.convert("RGBA").getdata() if p[3] and p[:3] in prop_colours) >= min_px for f in frames)


def check_manifest(path):
    m = json.load(open(path))
    base = os.path.dirname(os.path.abspath(path))
    crop = m.get("stage", {}).get("crop1x") or m.get("stage", {}).get("crop2x") or [0, 0, 10 ** 6, 10 ** 6]
    errs = []
    for frame_id, moment in m.get("moments", {}).items():
        for variant, v in moment.get("variants", {}).items():
            for layer in v.get("layers", []):
                where = f"{frame_id}/{variant}/{layer.get('who') or layer.get('prop') or layer.get('seat')}"
                files = list(layer.get("frames", [])) + ([layer["hold"]] if layer.get("hold") else [])
                for f in files:
                    full = f if os.path.isabs(f) else os.path.join(base, f)
                    if not os.path.exists(full):
                        errs.append(f"missing {f}")
                if layer.get("kind") == "once" and not layer.get("hold"):
                    errs.append(f"{where}: needs a hold frame")
                if "x" in layer and not (crop[0] <= layer["x"] <= crop[2] and crop[1] <= layer.get("y", 0) <= crop[3]):
                    errs.append(f"{where}: position {layer['x']},{layer.get('y')} outside the stage")
    return errs


def check_anchors(boxes):
    """Frames must not slide: a character with a standing pose (stand-case, stand) shares one x anchor across all its
    poses, the centre of that pose's box; the conductor shares one, his small podium's centre; anything else shares one
    per animation (name-N), the centre of its union box."""
    ref = {"conductor": still.CONDUCTOR_X}
    for k, b in boxes.items():
        who, _, name = k.partition("/")
        if name in ("stand-case", "stand") and who not in ref and who != "props":  # props/stand is the music stand
            ref[who] = (b[2] + b[4]) / 2
    groups, errs = {}, []
    for k, b in boxes.items():
        groups.setdefault(re.sub(r"-\d+$", "", k), []).append((k, b))
    for stem, fs in groups.items():
        want = (min(b[2] for _, b in fs) + max(b[4] for _, b in fs)) / 2
        for k, b in fs:
            w = ref.get(k.split("/")[0], want)
            if len(b) < 7 or b[6] != w:
                errs.append(f"{k}: anchor {b[6] if len(b) > 6 else None}, want {w}")
    return errs


STANDING = ("stand-case", "stand", "wait", "walk", "step-forward", "idle", "turn-away")


def check_body_x(final_dir, tol=1.0):
    """The head must sit at the same canvas x (within tol px) in every standing frame of a character, else the body
    jumps when a scene switches pose. Head = mean x of the top 5 opaque rows."""
    errs = []
    for who in sorted(os.listdir(final_dir)):
        d = os.path.join(final_dir, who)
        if who == "rejected" or not os.path.isdir(d):
            continue
        heads = {}
        for f in sorted(os.listdir(d)):
            if not f.endswith(".png") or re.sub(r"(-\d+)?\.png$", "", f) not in STANDING:
                continue
            im = Image.open(os.path.join(d, f)).convert("RGBA")
            rows = [[x for x in range(im.width) if im.getpixel((x, y))[3]] for y in range(im.height)]
            top = [r for r in rows if r][:5]
            heads[f] = sum(sum(r) / len(r) for r in top) / len(top)
        if heads and max(heads.values()) - min(heads.values()) > tol:
            errs.append(f"{who}: head x varies {min(heads.values()):.1f}..{max(heads.values()):.1f} across standing poses")
    return errs


if __name__ == "__main__":
    args = sys.argv[1:]
    errs = []
    if args[:1] == ["--anchors"]:
        errs = check_anchors(json.load(open(args[1]))["boxes"])
    elif args[:1] == ["--body-x"]:
        errs = check_body_x(args[1])
    elif args[:1] == ["--manifest"]:
        errs = check_manifest(args[1])
    else:
        size, pal = (40, 52), PAL
        if args[:1] == ["--backdrop"]:
            size, pal, args = None, BACKDROP_PAL, args[1:]
        elif args[:1] == ["--props"]:
            size, args = None, args[1:]
        boxes = None
        if args[:1] == ["--size"]:  # the setup cast: widened case frames are checked by their anchor
            size, args = tuple(int(v) for v in args[1].split("x")), args[2:]
            boxes = json.load(open(GEN))["boxes"]
        for p in args:
            errs += [f"{p}: {e}" for e in check_frame(p, pal, size=size, boxes=boxes)]
    print("\n".join(errs) or "ok")
    sys.exit(1 if errs else 0)
