"""The stage (the team map) for Team overview: design assets for Paper, not app code.

PixelLab drew every piece (see stage.json); this script only places them and times them:
- the band seated by how the team works, facing Assieme on the podium;
- today's lines as arcs over the band, sender to receiver, the path its notes fly (2 px, 3 px
  above 4 messages; wake-ups Assieme held: dotted, Assieme blue); names and counts are Paper text;
- four live moments, one at a time: a wake-up, an empty wake-up Assieme holds, an agent
  waiting, the answer.

Usage: compose.py            render stage-map-v3.gif (1x), stage-map-v3-2x.gif, story-1..4.png (2x)
       compose.py --check    run the self-check only
Spec: docs/superpowers/specs/2026-11-25-stage-as-the-map-design.md
"""
import math
import os
import sys
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
FINAL = os.path.join(HERE, "..", "states", "final")
W, H = 445, 125
CROP = (41, 85, 486, 210)  # of the 528 x 224 stage: curtains, backdrop room for the arcs, floor
BACK, FRONT = 97, 120
BLUE, WARM, MUTE, GROUND = (157, 184, 224), (255, 217, 160), (191, 178, 160), (23, 19, 15)
BAND_MS, COND_MS, STEP = 300, 150, 150  # band frame, conductor frame (8 = a 1.2 s bar), GIF frame
COND = (351, 109)  # podium: centre x, top surface y

TEAM_SIX = {
    # x of the 40 px slot's left edge, floor y; seated by structure (see the spec)
    "seats": {
        "reviewer": ("reviewer", 14, FRONT), "builder-1": ("violin", 62, FRONT),
        "planner": ("pianist", 128, BACK), "builder-2": ("cello", 160, FRONT),
        "tester": ("timpani", 222, FRONT), "builder-3": ("bass", 262, BACK),
    },
    "edges": [  # from, to, messages today, of which held by Assieme
        ("planner", "builder-1", 5, 0), ("planner", "builder-2", 6, 0), ("planner", "builder-3", 4, 0),
        ("reviewer", "builder-1", 3, 0), ("builder-2", "tester", 4, 0), ("tester", "builder-3", 2, 0),
        ("reviewer", "planner", 41, 38),
    ],
    # kind, start ms, from, to, flight ms, hold ms
    "moments": [
        ("wake", 1000, "planner", "builder-2", 2500, 0),
        ("empty", 7500, "reviewer", "planner", 1500, 3000),
        ("wait", 16000, "builder-3", "tester", 0, 0),
        ("answer", 24000, "tester", "builder-3", 2500, 0),
    ],
    "cycle": 32400,  # a multiple of the band loop (1.8 s) and the bar (1.2 s)
}

ART = {}


def art(key, path):
    if key not in ART:
        ART[key] = Image.open(path).convert("RGBA")
    return ART[key]


def foot(team, who):
    _, x, floor = team["seats"][who]
    return x + 20, floor - 2


def top_of(team, who):
    """The top of the musician's head (playing pose), on the stage."""
    name, x, floor = team["seats"][who]
    return floor - 52 + art(f"{name}-0", f"{FINAL}/{name}/playing-0.png").getbbox()[1]


def head(team, who):
    """Where arcs and notes start and land: just above the name label over the musician."""
    _, x, _ = team["seats"][who]
    return x + 20, top_of(team, who) - 12


def arc(a, b, u):
    """A point on the arc from a to b; longer arcs rise higher. Notes fly along these."""
    lift = 6 + 0.12 * math.dist(a, b)
    mx, my = (a[0] + b[0]) / 2, max(4, min(a[1], b[1]) - lift)
    v = 1 - u
    return v * v * a[0] + 2 * v * u * mx + u * u * b[0], v * v * a[1] + 2 * v * u * my + u * u * b[1]


def held_stop(team, frm, to):
    """Where a held note stops: about 28 px along its arc from the sender."""
    return min(0.45, 28 / max(1, math.dist(head(team, frm), head(team, to))))


def dots(img, a, b, colour, alpha, dash=0, offset=0, below=0):
    px = img.load()
    (x0, y0), (x1, y1) = a, b
    n = int(max(abs(x1 - x0), abs(y1 - y0)))
    for i in range(n + 1):
        if dash and ((i + offset) // dash) % 2:
            continue
        x, y = round(x0 + (x1 - x0) * i / max(n, 1)), round(y0 + (y1 - y0) * i / max(n, 1)) + below
        if 0 <= x < img.width and 0 <= y < img.height:
            r, g, b_, _ = px[x, y]
            px[x, y] = (round(r + (colour[0] - r) * alpha), round(g + (colour[1] - g) * alpha), round(b_ + (colour[2] - b_) * alpha), 255)


def chevron(img, a, b, colour, alpha):
    """A 4 px arrowhead at b, pointing from a to b."""
    d = math.dist(a, b) or 1
    ux, uy = (b[0] - a[0]) / d, (b[1] - a[1]) / d
    for side in (1, -1):
        tail = (b[0] - ux * 4 - uy * 3 * side, b[1] - uy * 4 + ux * 3 * side)
        for row in range(2):
            dots(img, tail, b, colour, alpha, below=row)


def overlay(team):
    """Text Paper draws over the 2x stage: a name above each musician, a count on each line."""
    names = [{"text": who, "x": (x + 20) * 2, "y": (top_of(team, who) - 2) * 2} for who, (_, x, floor) in team["seats"].items()]
    pills = []
    for frm, to, n, held in team["edges"]:
        a = arc(head(team, frm), head(team, to), .5)
        pills.append({"text": f"{held} held" if held else str(n), "held": bool(held),
                      "x": round(a[0] * 2), "y": round(a[1] * 2),
                      "hover": (f"{frm} → {to} · {n} wake-ups today, {held} with no new work, held by Assieme"
                                if held else f"{frm} → {to} · {n} messages today")})
    return {"names": names, "pills": pills}


def a_mark(img, x, y):
    """Assieme's A mark, 9 x 9, centred on x, y."""
    x, y = round(x) - 4, round(y) - 4
    for j in range(9):
        for i in range(9):
            img.putpixel((x + i, y + j), BLUE + (255,))
    for j, row in enumerate([".#.", "#.#", "###", "#.#", "#.#"]):
        for i, c in enumerate(row):
            if c == "#":
                img.putpixel((x + 3 + i, y + 2 + j), GROUND + (255,))


def wait_length(team, m):
    """A wait lasts until its answer lands."""
    for k, start, frm, to, fly, _ in team["moments"]:
        if k == "answer" and frm == m[3] and to == m[2]:
            return start + fly - m[1]
    return 4000


def span(team, m):
    return m[1], m[1] + m[4] + m[5] + (wait_length(team, m) if m[0] == "wait" else 0)


def live(team, t):
    """The moment on stage at time t (ms into the cycle): the newest one still running."""
    on = [m for m in team["moments"] if span(team, m)[0] <= t < span(team, m)[1]]
    return on[-1] if on else None


def stage_map(team, t):
    img = Image.open(f"{HERE}/stage-a.png").convert("RGBA").crop(CROP)
    m = live(team, t)
    waiting = next((w for w in team["moments"] if w[0] == "wait" and span(team, w)[0] <= t < span(team, w)[1]), None)

    # today's lines: an arc over the band from sender to receiver (the path its notes fly),
    # 2 px (3 px above 4 messages), a chevron where it lands; counts and names are text in Paper
    for frm, to, n, held in team["edges"]:
        colour, alpha, dash = (BLUE, .85, 2) if held else (WARM, .75, 0)
        pts = [arc(head(team, frm), head(team, to), i / 40) for i in range(41)]
        for row in range(3 if n > 4 and not held else 2):
            for i, (p0, p1) in enumerate(zip(pts, pts[1:])):
                if not dash or i % 2 == 0:
                    dots(img, p0, p1, colour, alpha, below=row)
        chevron(img, pts[-4], pts[-1], colour, alpha)
    if waiting:
        dots(img, foot(team, waiting[2]), foot(team, waiting[3]), MUTE, .9, dash=2, offset=t // 200, below=2)

    # the band, back row first
    for who, (name, x, floor) in sorted(team["seats"].items(), key=lambda s: s[1][2]):
        if waiting and waiting[2] == who:
            im = art(f"{name}-rest", f"{FINAL}/{name}/resting.png")
            if team["seats"][waiting[3]][1] < x:
                im = im.transpose(Image.FLIP_LEFT_RIGHT)
        else:
            k = (t // BAND_MS) % 6
            im = art(f"{name}-{k}", f"{FINAL}/{name}/playing-{k}.png")
        img.alpha_composite(im, (x, floor - im.height))

    # the conductor: beating time, or holding a wake-up
    holding = bool(m and m[0] == "empty" and m[1] + m[4] * .8 <= t < m[1] + m[4] + m[5])
    k = (t // COND_MS) % 8
    c = art("hold", f"{HERE}/cond-hold.png") if holding else art(f"c{k}", f"{HERE}/cond-{k}.png")
    img.alpha_composite(c, (COND[0] - c.width // 2, COND[1] - c.height))

    # the moment itself
    if m:
        kind, start, frm, to, fly, hold = m
        k = t - start
        if kind in ("wake", "answer") and k < fly:
            x, y = arc(head(team, frm), head(team, to), k / fly)
            n = art("note", f"{HERE}/note.png")
            img.alpha_composite(n, (round(x) - n.width // 2, round(y) - n.height // 2))
        if kind == "empty" and k < fly + hold:
            x, y = arc(head(team, frm), head(team, to), min(k / fly, 1) * held_stop(team, frm, to))
            n = art("faded", f"{HERE}/note-faded.png")
            img.alpha_composite(n, (round(x) - n.width // 2, round(y) - n.height // 2))
            if holding:  # his raised palm plus the A mark say it; no line across the band
                a_mark(img, x, y - 12)
    return img


def self_check(team=TEAM_SIX):
    for who, (name, x, floor) in team["seats"].items():
        assert 0 <= x and x + 40 <= W and floor - 52 >= 0 and floor <= H, f"{who} off stage"
    for frm, to, *_ in team["edges"]:
        top = min(arc(head(team, frm), head(team, to), i / 20)[1] for i in range(21))
        assert top >= 3, f"arc {frm}->{to} leaves the stage"
    spans = sorted(span(team, m) + (m[0],) for m in team["moments"])
    for (s0, e0, k0), (s1, e1, k1) in zip(spans, spans[1:]):
        if k0 == "wait" and k1 == "answer":
            continue  # the answer ends the wait
        assert s1 - e0 >= 4000, f"{k0} and {k1} are less than 4 s apart"
    assert max(e for _, e, _ in spans) + 4000 <= team["cycle"], "no quiet before the loop restarts"
    assert team["cycle"] % (6 * BAND_MS) == 0 and team["cycle"] % (8 * COND_MS) == 0, "loop doesn't close"
    for k, _, frm, to, *_ in team["moments"]:
        if k == "empty":
            p = arc(head(team, frm), head(team, to), held_stop(team, frm, to))
            assert math.dist(p, head(team, frm)) <= 40, "held note drifts from the sender"
        if k == "wait":
            assert math.dist(foot(team, frm), foot(team, to)) >= 24, "waiting line too short"
    print("self-check passed")


if __name__ == "__main__":
    self_check()
    if "--check" in sys.argv:
        sys.exit(0)
    fs = [stage_map(TEAM_SIX, t) for t in range(0, TEAM_SIX["cycle"], STEP)]
    pal = [f.convert("P", palette=Image.ADAPTIVE) for f in fs]
    pal[0].save(f"{HERE}/stage-map-v3.gif", save_all=True, append_images=pal[1:], duration=STEP, loop=0)
    big = [f.resize((W * 2, H * 2), Image.NEAREST).convert("P", palette=Image.ADAPTIVE) for f in fs]
    big[0].save(f"{HERE}/stage-map-v3-2x.gif", save_all=True, append_images=big[1:], duration=STEP, loop=0)
    # storyboard: each moment at its clearest frame
    for i, t in enumerate([1000 + 1250, 7500 + 1500 + 1500, 16000 + 2000, 24000 + 1500], 1):
        stage_map(TEAM_SIX, t).resize((W * 2, H * 2), Image.NEAREST).save(f"{HERE}/story-v3-{i}.png")
    import json
    json.dump(overlay(TEAM_SIX), open(f"{HERE}/stage-map-overlay.json", "w"), indent=1)
    print(len(fs), "frames")
