"""Review sheet and playing-loop GIF from the final 1x states (final/<name>/).

Every image is drawn at its exported canvas position, so a musician that shifted between states
would show it. Actual size is shown on the list ground and on the Needs you row tint.
"""
import os
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
F = f"{HERE}/final"
BAND = [("planner · piano", "pianist"), ("reviewer · score", "reviewer"), ("builder-1 · violin", "violin"),
        ("builder-2 · cello", "cello"), ("builder-3 · bass", "bass"), ("tester · timpani", "timpani"),
        ("flute", "flute"), ("clarinet", "clarinet"), ("trumpet", "trumpet"), ("Assieme · conductor", "conductor")]
COLS = [("Playing", "playing-0"), ("Resting", "resting"), ("Needs you", "needs-you"), ("Stopped", "stopped")]
S, CELL, ROWH, LEFT = 3, 200, 230, 200
GROUND, TINT, TEXT, MUTE = "#17130F", "#3A211A", "#F1E7D6", "#A39582"


def draw(canvas, path, x, floor, scale):
    """Draw a state so its 40 x 52 slot sits at x, floor (Needs you's slot is at 8, 14)."""
    im = Image.open(path).convert("RGBA")
    ox, oy = (8, 14) if im.size == (56, 66) else (0, 0)
    big = im.resize((im.width * scale, im.height * scale), Image.NEAREST)
    canvas.alpha_composite(big, (x - ox * scale, floor - (oy + 52) * scale))


sheet = Image.new("RGBA", (LEFT + CELL * 4 + 260, 60 + ROWH * len(BAND)), GROUND)
d = ImageDraw.Draw(sheet)
for k, (h, _) in enumerate(COLS):
    d.text((LEFT + CELL * k + 10, 24), h, fill=MUTE)
d.text((LEFT + CELL * 4 + 10, 24), "Actual size, list and Needs you row", fill=MUTE)
for r, (label, name) in enumerate(BAND):
    floor = 60 + ROWH * (r + 1) - 16
    d.text((16, floor - 60), label, fill=TEXT)
    ax = LEFT + CELL * 4 + 10
    d.rectangle((ax + 168, floor - 60, ax + 250, floor + 4), fill=TINT)
    for k, (_, f) in enumerate(COLS):
        p = f"{F}/{name}/{f}.png"
        if os.path.exists(p):
            draw(sheet, p, LEFT + CELL * k + 30, floor, S)
            draw(sheet, p, ax + k * 42, floor, 1)
    if os.path.exists(f"{F}/{name}/needs-you.png"):
        draw(sheet, f"{F}/{name}/needs-you.png", ax + 190, floor, 1)
sheet.save(f"{HERE}/band-states.png")

# Every musician's playing loop side by side at 3x, on one floor line. 24 steps: loops of 6 and of 8 frames both end whole.
names = [n for _, n in BAND]
out = []
frames = {n: sum(f.startswith("playing-") for f in os.listdir(f"{F}/{n}")) for n in names}
for i in range(24):
    g = Image.new("RGBA", (130 * len(names), 190), GROUND)
    for k, n in enumerate(names):
        draw(g, f"{F}/{n}/playing-{i % frames[n]}.png", 5 + 130 * k, 180, 3)
    out.append(g.convert("P", palette=Image.ADAPTIVE))
out[0].save(f"{HERE}/band-playing.gif", save_all=True, append_images=out[1:], duration=200, loop=0)
print(f"{HERE}/band-states.png")
