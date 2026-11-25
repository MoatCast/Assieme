"""Lists the lone pixels of a scene that should join their neighbours: a pixel with no same-coloured 4-neighbour,
whose colour and all eight neighbours are grass, leaf, sky or cloud colours. Flowers, figures and wood stay as drawn.
Prints JSON [{x, y, color}] for draw_pixels. Usage: python3 despeckle.py scene.png [x0 y0 x1 y1]"""
import collections
import json
import sys

from PIL import Image

NATURE = {'e3f1fb', 'bfdff7', '8ec5f0', '5fa6e6', '2f84d8', '1a6fd1', 'd6e4f0', 'afc6dc',
          'c9e6a0', '9fd08a', '6fb85e', '549f4b', '3c7f3a', '2a5f2e', '1b4224'}


def changes(im, box=None):
    px = im.load()
    hx = lambda c: '%02x%02x%02x' % c[:3]  # noqa: E731
    x0, y0, x1, y1 = box or (1, 1, im.width - 1, im.height - 1)
    out = []
    for y in range(max(1, y0), min(im.height - 1, y1)):
        for x in range(max(1, x0), min(im.width - 1, x1)):
            c = px[x, y]
            if hx(c) not in NATURE or any(px[a, b] == c for a, b in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1))):
                continue
            n = [px[x + i, y + j] for i in (-1, 0, 1) for j in (-1, 0, 1) if i or j]
            if all(hx(v) in NATURE for v in n):
                out.append({'x': x, 'y': y, 'color': '#' + hx(collections.Counter(n).most_common(1)[0][0])})
    return out


if __name__ == '__main__':
    im = Image.open(sys.argv[1]).convert('RGBA')
    box = tuple(map(int, sys.argv[2:6])) if len(sys.argv) > 2 else None
    print(json.dumps(changes(im, box)))
