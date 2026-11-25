"""Big team stage (owner, 25 Nov 2026): each group is a section of the orchestra, the whole team on one stage.
12 agents: planner (piano, front, beside the conductor) + backend 4 + frontend 4 + tests 3. No repeated musicians.
Section signs, name tags and the hover state are Paper/app UI; this script draws the band and prints where tags go.

bigteam-default.png: everyone in place, the planner raising a hand (Needs you), done agents resting at 80 %.
bigteam-hover.png: the frontend section hovered; the other sections and the conductor dim to 40 %, the planner (its partner) stays lit.
"""
import os
import stage_v2 as s
from stage_v2 import c
from PIL import Image

BACK, FRONT = 72, 95   # floor lines (1x): standing or raised players behind, seated in front
# agent: (musician, slot x, floor, section, state)
SEATS = {
    "api-builder":   ("flute", 32, BACK, "backend", "playing"),
    "db-builder":    ("trumpet", 67, BACK, "backend", "playing"),
    "api-reviewer":  ("reviewer", 22, FRONT, "backend", "playing"),
    "schema-writer": ("clarinet", 60, FRONT, "backend", "done"),
    "ui-builder":    ("violin", 112, FRONT, "frontend", "playing"),
    "form-builder":  ("cello", 160, FRONT, "frontend", "playing"),
    "style-builder": ("bass", 124, BACK, "frontend", "playing"),
    "ui-reviewer":   ("harp", 176, BACK, "frontend", "playing"),
    "test-writer":   ("timpani", 224, BACK, "tests", "playing"),
    "e2e-runner":    ("horn", 206, FRONT, "tests", "playing"),
    "test-reviewer": ("tuba", 240, FRONT, "tests", "done"),
    "planner":       ("pianist", 280, FRONT, None, "needs-you"),
}
SECTIONS = ("backend", "frontend", "tests")


def shade(im, k):
    r, g, b, a = im.split()
    return Image.merge("RGBA", [ch.point(lambda v: int(v * k)) for ch in (r, g, b)] + [a])


def sprite(name, state):
    d = f"{c.FINAL}/{name}"
    if state == "needs-you":
        return Image.open(f"{d}/needs-you.png").convert("RGBA"), (-8, -14)  # 40x52 window sits at (8, 14)
    f = "resting" if state == "done" else "playing-2"
    im = Image.open(f"{d}/{f}.png").convert("RGBA")
    return (shade(im, .8) if state == "done" else im), (0, 0)


def draw(hover=None):
    img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA").crop(c.CROP)
    tags = {}
    for who, (name, x, floor, sec, state) in sorted(SEATS.items(), key=lambda kv: kv[1][2]):
        if not os.path.exists(f"{c.FINAL}/{name}"):
            print("missing", name)
            continue
        im, (ox, oy) = sprite(name, state)
        if hover and sec not in (hover, None):  # the planner hands this section its work, so it stays lit
            im = shade(im, .4)
        top = floor - 52 + oy
        img.alpha_composite(im, (x + ox, top))
        head = top + im.getbbox()[1]
        tags[who] = ((x + 20) * 2, head * 2 - 22)  # tag centre x, tag top (2x)
    cond = c.art("c2", f"{c.HERE}/cond-2.png")
    img.alpha_composite(shade(cond, .4) if hover else cond, (c.COND[0] - cond.width // 2, c.COND[1] - cond.height))
    return img.resize((img.width * 2, img.height * 2), Image.NEAREST), tags


if __name__ == "__main__":
    assert len({v[0] for v in SEATS.values()}) == len(SEATS), "a musician is repeated"
    for name, hv in (("default", None), ("hover", "frontend")):
        im, tags = draw(hv)
        im.save(f"{c.HERE}/bigteam-{name}.png")
    for who, (x, top) in sorted(tags.items(), key=lambda kv: kv[1][0]):
        print(f"{who:14} {SEATS[who][3] or '-':9} centre {x:4} top {top}")
    for sec in SECTIONS:
        xs = [(SEATS[w][1] + 20) * 2 for w in SEATS if SEATS[w][3] == sec]
        print(sec, "centre", (min(xs) + max(xs)) // 2)
