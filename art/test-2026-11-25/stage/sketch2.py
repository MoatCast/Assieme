"""Sketches, round 2: name plates and the held story. Throwaway; text and plates are Paper.

1: at rest. 2: a routine note from the reviewer heads for the planner but drops toward his
name plate (held). 3: held, nothing on stage moves for it. 4: the planner is free; the held
notes rise from his plate to him.
Seats are spread so every plate fits under its musician (plate centres printed at 2x).
"""
import compose as c
from PIL import Image

c.CROP, c.H, c.COND = (41, 110, 486, 210), 100, (351, 84)
SEATS = {
    "reviewer": ("reviewer", 14, 95), "builder-1": ("violin", 66, 95),
    "planner": ("pianist", 122, 72), "builder-2": ("cello", 172, 95),
    "tester": ("timpani", 226, 95), "builder-3": ("bass", 272, 72),
}
T = dict(c.TEAM_SIX, seats=SEATS)


def base(t):
    img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA").crop(c.CROP)
    for who, (name, x, floor) in sorted(SEATS.items(), key=lambda s: s[1][2]):
        im = c.art(f"{name}-{(t // 300) % 6}", f"{c.FINAL}/{name}/playing-{(t // 300) % 6}.png")
        img.alpha_composite(im, (x, floor - im.height))
    k = (t // 150) % 8
    cond = c.art(f"c{k}", f"{c.HERE}/cond-{k}.png")
    img.alpha_composite(cond, (c.COND[0] - cond.width // 2, c.COND[1] - cond.height))
    return img


def note(img, p, faded=False):
    n = c.art("faded" if faded else "note", f"{c.HERE}/{'note-faded' if faded else 'note'}.png")
    img.alpha_composite(n, (round(p[0]) - n.width // 2, round(p[1]) - n.height // 2))


def bez(a, b, u, lift):
    mx, my = (a[0] + b[0]) / 2, min(a[1], b[1]) - lift
    v = 1 - u
    return v * v * a[0] + 2 * v * u * mx + u * u * b[0], v * v * a[1] + 2 * v * u * my + u * u * b[1]


plate = (SEATS["planner"][1] + 20, 19)  # the planner's plate, just above his head
s1 = base(0)
s2 = base(300)
note(s2, bez(c.head(T, "reviewer"), plate, .7, 6), faded=True)
s3 = base(600)
s4 = base(900)
for u in (.35, .7):
    note(s4, bez(plate, (plate[0], plate[1] + 22), u, 0))
for i, im in enumerate([s1, s2, s3, s4], 1):
    im.resize((im.width * 2, im.height * 2), Image.NEAREST).save(f"{c.HERE}/sketch2b-{i}.png")
for who, (_, x, _) in SEATS.items():
    print(who, (x + 20) * 2)
