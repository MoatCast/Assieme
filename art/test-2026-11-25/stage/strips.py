"""Stage stills for three Main window frames that used to show a 1x band row (2x, 890 x 200).
Row state → pose as in the pixel art brief: Starting → Resting; Done → Resting at 80 %; Working → Playing.
stage-starting.png: team starting, all resting, Assieme conducting.
stage-first.png: first team, all playing, the planner's note on its way to builder-2.
stage-quiet.png: all quiet, the tester done (resting, dimmed), a note from the planner to builder-1.
Name tags are Paper.
"""
import stage_v2 as s
from stage_v2 import c
from PIL import Image


def dim(im, k=.8):
    r, g, b, a = im.split()
    return Image.merge("RGBA", [ch.point(lambda v: int(v * k)) for ch in (r, g, b)] + [a])


def still(pose, out, note=None):
    img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA").crop(c.CROP)
    for who, (name, x, floor) in sorted(s.SEATS.items(), key=lambda kv: kv[1][2]):
        p = pose(who)
        im = c.art(f"{name}-{p}", f"{c.FINAL}/{name}/{'resting' if p == 'done' else p}.png")
        img.alpha_composite(dim(im) if p == "done" else im, (x, floor - im.height))
    cond = c.art("c2", f"{c.HERE}/cond-2.png")
    img.alpha_composite(cond, (c.COND[0] - cond.width // 2, c.COND[1] - cond.height))
    if note:
        s.note(img, s.bez(s.head(note[0]), s.head(note[1]), .55, 14))
    img.resize((img.width * 2, img.height * 2), Image.NEAREST).save(f"{c.HERE}/{out}")


if __name__ == "__main__":
    still(lambda w: "resting", "stage-starting.png")
    still(lambda w: "playing-2", "stage-first.png", ("planner", "builder-2"))
    still(lambda w: "done" if w == "tester" else "playing-2", "stage-quiet.png", ("planner", "builder-1"))
    print("3 stills")
