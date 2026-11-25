"""Still of the approved hover view (proto/stage-v3.html): the planner in focus. Its partners stay lit, the tester
dims, the conductor stays lit because Assieme holds the reviewer's notes. Name tags and chips are Paper.
Output: sketch3-hover.png (2x, 890 x 200).
"""
import stage_v2 as s
from stage_v2 import c
from PIL import Image

FOCUS, DIM = "planner", {"tester"}


def dim(im):
    r, g, b, a = im.split()
    return Image.merge("RGBA", [ch.point(lambda v: int(v * .4)) for ch in (r, g, b)] + [a])


img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA").crop(c.CROP)
for who, (name, x, floor) in sorted(s.SEATS.items(), key=lambda kv: kv[1][2]):
    im = c.art(f"{name}-2", f"{c.FINAL}/{name}/playing-2.png")
    img.alpha_composite(dim(im) if who in DIM else im, (x, floor - im.height))
cond = c.art("c2", f"{c.HERE}/cond-2.png")
img.alpha_composite(cond, (c.COND[0] - cond.width // 2, c.COND[1] - cond.height))
s.TAG_TOP["builder-3"] = 18  # as in the prototype, so its chips fit
s.note(img, s.bez(s.head("planner"), s.head("builder-2"), .55, 14))
s.note(img, s.bez(s.head("reviewer"), s.tag_point("planner"), .7, 10), faded=True)
img.resize((img.width * 2, img.height * 2), Image.NEAREST).save(f"{c.HERE}/sketch3-hover.png")
print("sketch3-hover.png")
