"""Remaps every pixel of a PNG to the nearest colour of art/palette/assieme.hex (alpha below 128 becomes transparent).
Usage: python3 remap.py in.png out.png  (with --check: exit 1 if any opaque pixel is off the palette)."""
import os
import sys

from PIL import Image

HEX = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'palette', 'assieme.hex')
PALETTE = [tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) for h in open(HEX).read().split()]


def nearest(c):
    # shortcut: plain RGB distance weighted for the eye (redmean); Lab would be finer, upgrade if hues drift
    r = c[0]
    return min(PALETTE, key=lambda p: (2 + (r + p[0]) / 512) * (c[0] - p[0]) ** 2 + 4 * (c[1] - p[1]) ** 2
               + (2 + (255 - (r + p[0]) / 2) / 256) * (c[2] - p[2]) ** 2)


def remap(img):
    img = img.convert('RGBA')
    cache = {}
    px = img.load()
    for y in range(img.height):
        for x in range(img.width):
            r, g, b, a = px[x, y]
            if a < 128:
                px[x, y] = (0, 0, 0, 0)
            else:
                px[x, y] = cache.setdefault((r, g, b), nearest((r, g, b))) + (255,)
    return img


def off_palette(img):
    s = set(PALETTE)
    return [xy for xy, c in ((xy, img.getpixel(xy)) for xy in ((x, y) for y in range(img.height) for x in range(img.width)))
            if c[3] and c[:3] not in s]


assert len(PALETTE) == 50 and nearest((255, 255, 255)) == (0xfb, 0xfb, 0xf8)

if __name__ == '__main__':
    if sys.argv[1] == '--check':
        bad = off_palette(Image.open(sys.argv[2]).convert('RGBA'))
        print(f'{len(bad)} pixels off the palette', bad[:10])
        sys.exit(1 if bad else 0)
    out = remap(Image.open(sys.argv[1]))
    assert not off_palette(out)
    out.save(sys.argv[2])
