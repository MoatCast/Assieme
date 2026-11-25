"""The stage for Team overview, approved direction (25 Nov 2026): notes, name tags, held notes.

PixelLab drew every piece; this script only places and times them (same moments and pace as
proto/stage-v2.html, which the owner approved in motion). Name tags and the held badge are
Paper/app UI, not pixels. Output: stage-v2.gif (1x, 445 x 100, 36 s loop at 150 ms a frame).
"""
import compose as c
from PIL import Image

c.CROP, c.COND = (41, 110, 486, 210), (351, 84)
SEATS = {  # x of the 40 px slot, floor y; name tag top at 2x
    "reviewer": ("reviewer", 14, 95), "builder-1": ("violin", 66, 95),
    "planner": ("pianist", 122, 72), "builder-2": ("cello", 172, 95),
    "tester": ("timpani", 226, 95), "builder-3": ("bass", 272, 72),
}
TAG_TOP = {"reviewer": 70, "builder-1": 68, "planner": 32, "builder-2": 62, "tester": 66, "builder-3": 14}
CYCLE, STEP = 36000, 150  # a multiple of the band loop (1.8 s) and the bar (1.2 s)
MOMENTS = [  # kind, start ms, from, to, flight ms
    ("wake", 2000, "planner", "builder-2", 2500),
    ("hold", 9000, "reviewer", "planner", 2500),
    ("wake", 16000, "builder-2", "tester", 2500),
    ("hold", 23000, "reviewer", "planner", 2500),
    ("release", 30000, "planner", "planner", 2000),
]


def head(w):
    _, x, floor = SEATS[w]
    return x + 20, floor - 56


def tag_point(w):
    return SEATS[w][1] + 20, TAG_TOP[w] / 2 + 9


def bez(a, b, u, lift):
    mx, my = (a[0] + b[0]) / 2, min(a[1], b[1]) - lift
    v = 1 - u
    return v * v * a[0] + 2 * v * u * mx + u * u * b[0], v * v * a[1] + 2 * v * u * my + u * u * b[1]


def ease(u):
    return 2 * u * u if u < .5 else 1 - (-2 * u + 2) ** 2 / 2


def note(img, p, faded=False):
    n = c.art("faded" if faded else "note", f"{c.HERE}/{'note-faded' if faded else 'note'}.png")
    img.alpha_composite(n, (round(p[0]) - n.width // 2, round(p[1]) - n.height // 2))


def frame(t):
    img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA").crop(c.CROP)
    for who, (name, x, floor) in sorted(SEATS.items(), key=lambda s: s[1][2]):
        im = c.art(f"{name}-{(t // 300) % 6}", f"{c.FINAL}/{name}/playing-{(t // 300) % 6}.png")
        img.alpha_composite(im, (x, floor - im.height))
    k = (t // STEP) % 8
    cond = c.art(f"c{k}", f"{c.HERE}/cond-{k}.png")
    img.alpha_composite(cond, (c.COND[0] - cond.width // 2, c.COND[1] - cond.height))
    held = sum(1 for m in MOMENTS if m[0] == "hold" and t >= m[1] + m[4])
    for kind, start, frm, to, fly in MOMENTS:
        u = (t - start) / fly
        if not 0 <= u < 1:
            continue
        u = ease(u)
        if kind == "wake":
            note(img, bez(head(frm), head(to), u, 14))
        elif kind == "hold":
            note(img, bez(head(frm), tag_point(to), u, 10), faded=True)
        else:  # the held notes drop from the tag to the planner, one after another
            for i in range(max(held, 1)):
                ui = min(1, max(0, u * 1.3 - i * .25))
                if 0 < ui < 1:
                    note(img, bez(tag_point(frm), head(frm), ui, 0))
    return img


if __name__ == "__main__":
    assert all(b[1] - (a[1] + a[4]) >= 4000 for a, b in zip(MOMENTS, MOMENTS[1:])), "moments too close"
    assert CYCLE % (6 * 300) == 0 and CYCLE % (8 * STEP) == 0, "loop does not close"
    assert MOMENTS[-1][1] + MOMENTS[-1][4] + 4000 <= CYCLE, "no quiet before the loop restarts"
    fs = [frame(t).convert("P", palette=Image.ADAPTIVE) for t in range(0, CYCLE, STEP)]
    fs[0].save(f"{c.HERE}/stage-v2.gif", save_all=True, append_images=fs[1:], duration=STEP, loop=0)
    print(len(fs), "frames")
