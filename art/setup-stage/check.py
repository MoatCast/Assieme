"""Check setup-stage art: frame size, palette, held props, and the manifest.

python3 art/setup-stage/check.py <png>...            frames, 40 x 52 each
python3 art/setup-stage/check.py --props <png>...    props and backdrops, any size
python3 art/setup-stage/check.py --manifest <json>
Exits 1 and lists every failure.
"""
import json
import os
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
HEX = [l.strip() for l in open(os.path.join(REPO, "art/palette/assieme.hex")) if l.strip()]
PAL = [tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) for h in HEX]


def check_frame(path, pal, size=(40, 52)):
    im = Image.open(path).convert("RGBA")
    errs = []
    if size and im.size != tuple(size):
        errs.append(f"size {im.width}x{im.height}, want {size[0]}x{size[1]}")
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


if __name__ == "__main__":
    args = sys.argv[1:]
    errs = []
    if args[:1] == ["--manifest"]:
        errs = check_manifest(args[1])
    else:
        props = args[:1] == ["--props"]
        for p in args[1:] if props else args:
            errs += [f"{p}: {e}" for e in check_frame(p, PAL, size=None if props else (40, 52))]
    print("\n".join(errs) or "ok")
    sys.exit(1 if errs else 0)
