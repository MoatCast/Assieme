"""Put the one "!" badge beside each musician's raised hand, the same way for everyone.

The badge (PixelLab create_image_pro job bc039da2, option 1) sits next to the raised hand, level
with the fingertips, with its tail pointing at the hand. It goes on the right of the hand when
that is clear of the musician, otherwise on the left (mirrored, so the tail still points at the
hand). It never covers the musician. The canvas grows to fit the badge.
"""
import os
from PIL import Image, ImageOps

HERE = os.path.dirname(os.path.abspath(__file__))
badge = Image.open(f"{HERE}/tries/badge/1.png").convert("RGBA")
badge = badge.crop(badge.getbbox())  # 12 x 13, tail at bottom left
BW, BH = badge.size
M = 16  # working margin around the figure


def overlap(im, x, y):
    """Opaque figure pixels under the badge (with a 1 px gap) at (x, y)."""
    n = 0
    for by in range(y - 1, y + BH + 1):
        for bx in range(x - 1, x + BW + 1):
            if 0 <= bx < im.width and 0 <= by < im.height and im.getpixel((bx, by))[3]:
                n += 1
    return n


def needs_you(raised_path, out_path):
    src = Image.open(raised_path).convert("RGBA")
    im = Image.new("RGBA", (src.width + 2 * M, src.height + M))
    im.alpha_composite(src, (M, M))
    left, top, right, _ = im.getbbox()
    xs = [x for x in range(im.width) if im.getpixel((x, top))[3]]
    hand_x = xs[len(xs) // 2]
    # lowest clear spot next to the hand: start level with the fingertips (badge top 2 px
    # above them) and lift only as far as needed to clear the musician
    spot = None
    for lift in range(0, BH):
        y = top - 2 - lift
        for dx in range(2, 7):
            for b, x in ((badge, hand_x + dx), (ImageOps.mirror(badge), hand_x - dx - BW + 1)):
                if overlap(im, x, y) == 0:
                    spot = (b, x, y)
                    break
            if spot:
                break
        if spot:
            break
    b, x, y = spot
    im.alpha_composite(b, (x, y))
    im.crop(im.getbbox()).save(out_path)


if __name__ == "__main__":
    folders = {"pianist": f"{HERE}/../pianist"}
    for n in ["pianist", "reviewer", "violin", "cello", "bass", "timpani", "flute", "clarinet", "trumpet"]:
        d = folders.get(n, f"{HERE}/{n}")
        if os.path.exists(f"{d}/needs-you.png") and not os.path.exists(f"{d}/needs-you-v1.png"):
            os.rename(f"{d}/needs-you.png", f"{d}/needs-you-v1.png")
        needs_you(f"{HERE}/tries/{n}-raise.png", f"{d}/needs-you.png")
        print(n, Image.open(f"{d}/needs-you.png").size)
