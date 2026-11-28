"""Clean PixelLab output into 1x setup-stage frames.

python3 art/setup-stage/clean.py <who> <motion> <src_dir> --base <png> [--loop] [--reverse]

Each source frame in <src_dir> (sorted by name) is placed on the 96 px working canvas, matched
onto --base (a pose with the same posture: a walk is matched to stand-case, never a seated pose),
cut to the slot (--size, 56 x 56 for the setup cast) with the base's feet on the slot floor, and finished (palette remap to the
base's colours plus the band palette, lit edge). Writes final/<who>/<motion>-<n>.png.
"""
import argparse
import importlib.util
import os
import sys

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
STATES = os.path.join(os.path.dirname(HERE), "test-2026-11-25", "states")

# Load states/build.py by path: a plain `import build` could find another file of that name.
# Its badge.py loads tries/badge/1.png from its own folder, so that folder goes first on the path.
sys.path.insert(0, STATES)
_spec = importlib.util.spec_from_file_location("states_build", os.path.join(STATES, "build.py"))
states_build = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(states_build)


def order(frames, loop=False, reverse=False):
    """Frame order: reversed for a motion played backwards; forward and back for a loop."""
    f = list(reversed(frames)) if reverse else list(frames)
    return f + f[-2:0:-1] if loop else f


def clean(base_path, sources, loop=False, reverse=False, size=None, one_offset=False):
    """one_offset: match only the first source and move every frame by that offset. Use it for an animation, whose
    frames share one canvas with the feet fixed: matching each frame alone slides a crouch or a reach off the floor."""
    sb = states_build
    base = sb.rgba(base_path)
    pal = sb.PAL  # the band palette only: PixelLab rotations add shades outside it
    placed_base = sb.place(base, (0, 0))
    l, t, r, b = placed_base.getbbox()
    w, h = size or (sb.W, sb.H)  # the band uses 40 x 52; the setup cast uses 56 x 56 so an open case fits
    origin = ((l + r) // 2 - w // 2, b - h)
    out = []
    off = sb.match(base, sb.rgba(sources[0])) if one_offset else None
    for s in order(sources, loop, reverse):
        im = sb.rgba(s)
        img, _lost = sb.cut(sb.place(im, off or sb.match(base, im)), origin, w, h)
        out.append(sb.remap(sb.finish(img, pal), pal))  # the lit edge lifts dark pixels off the palette; snap them back
    return out


if __name__ == "__main__":
    a = argparse.ArgumentParser()
    a.add_argument("who")
    a.add_argument("motion")
    a.add_argument("src_dir")
    a.add_argument("--base", required=True)
    a.add_argument("--loop", action="store_true")
    a.add_argument("--reverse", action="store_true")
    a.add_argument("--size", default="56x56", help="slot WxH (56x56 for the setup cast)")
    o = a.parse_args()
    src = sorted(os.path.join(o.src_dir, f) for f in os.listdir(o.src_dir) if f.endswith(".png"))
    d = os.path.join(HERE, "final", o.who)
    os.makedirs(d, exist_ok=True)
    size = tuple(int(v) for v in o.size.split("x"))
    for n, im in enumerate(clean(o.base, src, o.loop, o.reverse, size)):
        im.save(os.path.join(d, f"{o.motion}-{n}.png"))
    print(f"{o.who}/{o.motion}: {n + 1} frames")
