"""First run art (design assets for Paper): the suggested team's musicians and the closing moment.

- fr-violin.gif, fr-reviewer.gif: each musician's playing loop at 2x (80 x 104), for the suggested-team card.
- fr-splash.png: the full stage at 2x with only the first team (builder on violin, reviewer) seated,
  resting, and Assieme on the podium: the moment before the first team starts.
Same art and stage as welcome.py; no new PixelLab art.
"""
import compose as c
from PIL import Image

OX, OY, FLOOR = 41, 110, 95          # Team overview crop origin in the full stage; front-row floor
FIRST_TEAM = {"reviewer": 214, "violin": 262}   # x of the 40 px slot in the crop, beside the podium
CROP = (34, 0, 426, 224)


def loop(name):
    fs = [Image.open(f"{c.FINAL}/{name}/playing-{k}.png").convert("RGBA") for k in range(6)]
    fs = [f.resize((80, 104), Image.NEAREST) for f in fs]
    pal = [f.convert("P", palette=Image.ADAPTIVE) for f in fs]
    pal[0].save(f"{c.HERE}/fr-{name}.gif", save_all=True, append_images=pal[1:], duration=300, loop=0,
                disposal=2, transparency=0)


def splash():
    img = Image.open(f"{c.HERE}/stage-a.png").convert("RGBA")
    for name, x in FIRST_TEAM.items():
        im = c.art(name, f"{c.FINAL}/{name}/resting.png")
        img.alpha_composite(im, (x + OX, FLOOR + OY - im.height))
    cond = c.art("c0", f"{c.HERE}/cond-0.png")
    img.alpha_composite(cond, (351 + OX - cond.width // 2, 84 + OY - cond.height))
    img = img.crop(CROP)
    img.resize((img.width * 2, img.height * 2), Image.NEAREST).save(f"{c.HERE}/fr-splash.png")


if __name__ == "__main__":
    assert FIRST_TEAM["violin"] - FIRST_TEAM["reviewer"] >= 40, "musicians overlap"
    for n in ("violin", "reviewer"):
        loop(n)
    splash()
    print("ok")
