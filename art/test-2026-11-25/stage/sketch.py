"""Sketches for the stage, direction 1+2: notes instead of lines, focus on hover. Throwaway.

A: at rest. B: a note hops from planner to builder-2. C: Assieme holds an empty wake-up
(the note stops above the reviewer with the A mark, the conductor's palm raised).
D: hovering builder-2: the agents it works with stay lit, the rest dim.
Text (names, the hover card) is added in Paper, not drawn here.
"""
import compose as c
from PIL import Image

c.CROP, c.H, c.BACK, c.FRONT, c.COND = (41, 110, 486, 210), 100, 72, 95, (351, 84)
T = dict(c.TEAM_SIX)
T["seats"] = {w: (n, x, 72 if f == 97 else 95) for w, (n, x, f) in c.TEAM_SIX["seats"].items()}


def dim(sprite, k=0.45):
    """A darker copy of a sprite (only its own pixels), toward the stage ground."""
    out = sprite.copy()
    px = out.load()
    for y in range(out.height):
        for x in range(out.width):
            r, g, b, a = px[x, y]
            if a:
                px[x, y] = (int(r * k + 23 * (1 - k)), int(g * k + 19 * (1 - k)), int(b * k + 15 * (1 - k)), a)
    return out


def base(t, lit=None):
    """The stage at time t with no lines; with lit, everyone outside it dimmed."""
    img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA").crop(c.CROP)
    for who, (name, x, floor) in sorted(T["seats"].items(), key=lambda s: s[1][2]):
        im = c.art(f"{name}-{(t // 300) % 6}", f"{c.FINAL}/{name}/playing-{(t // 300) % 6}.png")
        img.alpha_composite(dim(im) if lit and who not in lit else im, (x, floor - im.height))
    k = (t // 150) % 8
    cond = c.art(f"c{k}", f"{c.HERE}/cond-{k}.png")
    img.alpha_composite(dim(cond) if lit else cond, (c.COND[0] - cond.width // 2, c.COND[1] - cond.height))
    return img


def note_at(img, frm, to, u, faded=False):
    x, y = c.arc(c.head(T, frm), c.head(T, to), u)
    n = c.art("faded" if faded else "note", f"{c.HERE}/{'note-faded' if faded else 'note'}.png")
    img.alpha_composite(n, (round(x) - n.width // 2, round(y) - n.height // 2))
    return x, y


a = base(0)
b = base(300)
note_at(b, "planner", "builder-2", .55)
cimg = base(600)
cond = c.art("hold", f"{c.HERE}/cond-hold.png")
cimg = base(600)
# conductor holding: redraw over his beat pose
patch = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA").crop(c.CROP).crop((c.COND[0] - 24, 20, c.COND[0] + 24, c.COND[1]))
cimg.paste(patch, (c.COND[0] - 24, 20))
cimg.alpha_composite(cond, (c.COND[0] - cond.width // 2, c.COND[1] - cond.height))
x, y = note_at(cimg, "reviewer", "planner", c.held_stop(T, "reviewer", "planner"), faded=True)
c.a_mark(cimg, x, y - 12)
d = base(900, lit={"builder-2", "planner", "tester"})
for i, im in enumerate([a, b, cimg, d]):
    im.resize((im.width * 2, im.height * 2), Image.NEAREST).save(f"{c.HERE}/sketch-{'abcd'[i]}.png")
print("ok")
