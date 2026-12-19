"""The Welcome scene (First run): the band playing on the full theatre stage, Assieme on the podium.

Same art and seating as the Team overview stage (stage_v2.py), shown whole: arch, curtain, backdrop.
The planner is in its Needs you pose, matching the question card Paper floats over the scene.
No notes fly here. Output: welcome-scene.gif (2x) and welcome-scene.png (first frame, 2x).
"""
import compose as c
import stage_v2 as s
from PIL import Image

OX, OY = 41, 110                   # Team overview crop origin in the full 528 x 224 stage
CROP = (34, 0, 426, 224)           # left curtain edge to just past the podium
NEEDS = "planner"
CYCLE, STEP = 3600, 150            # two band loops (1.8 s), three bars (1.2 s)


def frame(t):
    img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA")
    for who, (name, x, floor) in sorted(s.SEATS.items(), key=lambda q: q[1][2]):
        x, floor = x + OX, floor + OY
        if who == NEEDS:  # still pose; its 40 x 52 window sits at (8, 14) in the 56 x 66 canvas
            im = c.art("needs", f"{c.FINAL}/{name}/needs-you.png")
            img.alpha_composite(im, (x - 8, floor - 52 - 14))
        else:
            k = (t // 300) % 6
            im = c.art(f"{name}-{k}", f"{c.FINAL}/{name}/playing-{k}.png")
            img.alpha_composite(im, (x, floor - im.height))
    k = (t // STEP) % 8
    cond = c.art(f"c{k}", f"{c.HERE}/cond-{k}.png")
    img.alpha_composite(cond, (c.COND[0] + OX - cond.width // 2, 84 + OY - cond.height))
    img = img.crop(CROP)
    return img.resize((img.width * 2, img.height * 2), Image.NEAREST)


if __name__ == "__main__":
    assert CYCLE % 1800 == 0 and CYCLE % (8 * STEP) == 0, "loop does not close"
    fs = [frame(t) for t in range(0, CYCLE, STEP)]
    fs[0].save(f"{c.HERE}/welcome-scene.png")
    # One exact palette shared by every frame: per-frame adaptive palettes merged two wall colours that the PNG keeps,
    # so the back wall changed when the window went behind others and the PNG took over.
    colours = sorted({p[:3] for f in fs for p in f.getdata()})
    assert len(colours) <= 256, f"{len(colours)} colours do not fit one GIF palette"
    index = {col: i for i, col in enumerate(colours)}
    pal = []
    for f in fs:  # indexed by hand: PIL's quantize(palette=) rounds some colours to a neighbour
        p = Image.frombytes("P", f.size, bytes(index[q[:3]] for q in f.getdata()))
        p.putpalette([v for col in colours for v in col])
        pal.append(p)
    pal[0].save(f"{c.HERE}/welcome-scene.gif", save_all=True, append_images=pal[1:], duration=STEP, loop=0, optimize=False)
    with Image.open(f"{c.HERE}/welcome-scene.gif") as gif:  # frame 0 is the PNG, pixel for pixel
        assert gif.convert("RGB").tobytes() == fs[0].convert("RGB").tobytes(), "the GIF's first frame differs from the PNG"
    print(len(fs), "frames", fs[0].size)
