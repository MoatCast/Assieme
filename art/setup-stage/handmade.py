"""The setup stage's free motions, made from frames already in final/ (no PixelLab generation).

python3 art/setup-stage/handmade.py

- close-case: open-case played backwards
- turn-away: the standing frame, then its mirror (the app walks the mirrored sprite off)
- step-forward: the first half of the walk, ending on the standing frame
- wait, sit-idle, stagehand idle: a breathing loop, the upper body lowered by one pixel
"""
import glob
import os
import re

from PIL import Image, ImageOps

HERE = os.path.dirname(os.path.abspath(__file__))
PLAYERS = ("claude-code", "codex", "gemini-cli", "opencode", "cursor", "antigravity")


def breathe(im):
    """The upper body (above the hips, about 55% of the figure from the top) lowered by one pixel."""
    l, t, r, b = im.getbbox()
    split = t + int((b - t) * 0.55)
    out = im.copy()
    out.paste((0, 0, 0, 0), (0, t, im.width, split + 1))
    out.paste(im.crop((0, t, im.width, split)), (0, t + 1))
    return out


def turn_away(im):
    return [im, ImageOps.mirror(im)]


def frames(who, motion):
    ps = glob.glob(os.path.join(HERE, "final", who, f"{motion}-*.png"))
    ps = [p for p in ps if re.search(rf"/{re.escape(motion)}-\d+\.png$", p)]
    return [Image.open(p).convert("RGBA") for p in sorted(ps, key=lambda p: int(re.findall(r"(\d+)\.png$", p)[0]))]


def write(who, motion, ims):
    d = os.path.join(HERE, "final", who)
    for old in glob.glob(os.path.join(d, f"{motion}-*.png")):
        if re.search(rf"/{re.escape(motion)}-\d+\.png$", old):
            os.remove(old)
    for n, im in enumerate(ims):
        im.save(os.path.join(d, f"{motion}-{n}.png"))


def pose(who, name):
    return Image.open(os.path.join(HERE, "final", who, f"{name}.png")).convert("RGBA")


if __name__ == "__main__":
    for who in PLAYERS:
        stand = pose(who, "stand-case")
        write(who, "close-case", list(reversed(frames(who, "open-case"))))
        write(who, "turn-away", turn_away(stand))
        write(who, "step-forward", frames(who, "walk")[:4] + [stand])
        write(who, "wait", [stand, breathe(stand)])
        write(who, "sit-idle", [pose(who, "sit-case"), breathe(pose(who, "sit-case"))])
        print(who, "close-case turn-away step-forward wait sit-idle")
    write("stagehand", "idle", [pose("stagehand", "stand"), breathe(pose("stagehand", "stand"))])
    print("stagehand idle")
