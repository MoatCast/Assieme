"""The setup stage's free motions, made from frames already in final/ (no PixelLab generation).

python3 art/setup-stage/handmade.py

- close-case: open-case played backwards
- turn-away: the standing frame, then its mirror, head kept in place (the app walks the mirrored sprite off)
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


def head_x(im):
    """Mean x of the top 5 opaque rows, as check.check_body_x measures where a body stands."""
    rows = [[x for x in range(im.width) if im.getpixel((x, y))[3]] for y in range(im.height)]
    top = [r for r in rows if r][:5]
    return sum(sum(r) / len(r) for r in top) / len(top)


def turn_away(im):
    """The stand, then its mirror shifted so the head stays at the same x: mirrored about the canvas centre, an
    off-centre body jumped sideways on the flip (claude-code by 7 px)."""
    shift = round(2 * head_x(im) - im.width + 1)
    mirrored = Image.new("RGBA", im.size)
    mirrored.paste(ImageOps.mirror(im), (shift, 0))
    opaque = lambda f: sum(1 for p in f.getdata() if p[3])  # noqa: E731
    assert opaque(mirrored) == opaque(im), "the shifted mirror would cut the figure at the canvas edge"
    return [im, mirrored]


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
