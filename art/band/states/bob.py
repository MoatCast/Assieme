"""needs-you-1.png and needs-you-2.png for every band musician: the "!" bubble raised 1 and 2 px.

The figure stays still; only the bubble bobs (owner's choice, 29 Nov 2026). The bubble is the sprite's
smallest separate shape. Reads and writes app/src/assets/musicians/<name>/ and final/<name>/.

resting-1.png (idle breathing) was drawn by hand in PixelLab's pixelart_workbench: the shoulders and upper
chest of resting.png moved down 1 px under the chin with copy_region, in a box that leaves the head, the
chair and the instrument where they are (owner's choice: shoulders only). build.py replays those boxes.

    uv run --with pillow python art/band/states/bob.py
"""
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parents[3]
FOLDERS = [ROOT / "app/src/assets/musicians", ROOT / "art/band/states/final"]


def shapes(img):
    w, h = img.size
    px, seen, out = img.load(), set(), []
    for y in range(h):
        for x in range(w):
            if px[x, y][3] and (x, y) not in seen:
                stack, shape = [(x, y)], []
                seen.add((x, y))
                while stack:
                    p = stack.pop()
                    shape.append(p)
                    for dx in (-1, 0, 1):
                        for dy in (-1, 0, 1):
                            q = (p[0] + dx, p[1] + dy)
                            if 0 <= q[0] < w and 0 <= q[1] < h and q not in seen and px[q][3]:
                                seen.add(q)
                                stack.append(q)
                out.append(shape)
    return out


def bobbed(img, up):
    found = shapes(img)
    assert len(found) == 2, f"expected a figure and a bubble, found {len(found)} shapes"
    bubble = min(found, key=len)
    assert min(y for _, y in bubble) - up >= 0, "the raised bubble would leave the canvas"
    out = img.copy()
    for p in bubble:
        out.putpixel(p, (0, 0, 0, 0))
    for x, y in bubble:
        out.putpixel((x, y - up), img.getpixel((x, y)))
    return out


def bob(still):
    """Write needs-you-1.png and needs-you-2.png beside a needs-you.png."""
    img = Image.open(still).convert("RGBA")
    for up in (1, 2):
        bobbed(img, up).save(still.with_name(f"needs-you-{up}.png"))


if __name__ == "__main__":
    for folder in FOLDERS:
        for still in sorted(folder.glob("*/needs-you.png")):
            bob(still)
            print(still.parent.name, "ok")
