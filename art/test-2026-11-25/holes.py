"""Fills sky or cloud holes of 1-3 pixels that leaf colours enclose (noise in a canopy) with the leaf colour around them.
Prints JSON for the live editor. Usage: python3 holes.py scene.png x0 y0 x1 y1"""
import collections
import json
import sys

from PIL import Image

hx = lambda c: '%02x%02x%02x' % c[:3]  # noqa: E731
LIGHT = {'fbfbf8', 'f5f5f2', 'e8e7e6', 'e3f1fb', 'bfdff7', '8ec5f0', 'd6e4f0', 'afc6dc', 'c9c6bf'}
LEAF = {'c9e6a0', '9fd08a', '6fb85e', '549f4b', '3c7f3a', '2a5f2e', '1b4224', '4e2f1f', '432a17', '646261', '4f4d4c'}


def changes(im, box):
    px = im.load()
    x0, y0, x1, y1 = box
    seen, out = set(), []
    for y in range(y0, y1):
        for x in range(x0, x1):
            if (x, y) in seen or hx(px[x, y]) not in LIGHT:
                continue
            comp, stack, rim = [], [(x, y)], []
            seen.add((x, y))
            while stack and len(comp) <= 3:
                cx, cy = stack.pop()
                comp.append((cx, cy))
                for nx, ny in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
                    if not (0 <= nx < im.width and 0 <= ny < im.height):
                        rim.append(None)
                    elif hx(px[nx, ny]) in LIGHT:
                        if (nx, ny) not in seen:
                            seen.add((nx, ny))
                            stack.append((nx, ny))
                    else:
                        rim.append(hx(px[nx, ny]))
            if not stack and len(comp) <= 3 and rim and all(r in LEAF for r in rim):
                fill = collections.Counter(r for r in rim if r.startswith(('c9e', '9fd', '6fb', '549', '3c7', '2a5', '1b4'))
                                           ) or collections.Counter(rim)
                out += [{'x': a, 'y': b, 'color': '#' + fill.most_common(1)[0][0]} for a, b in comp]
    return out


if __name__ == '__main__':
    print(json.dumps(changes(Image.open(sys.argv[1]).convert('RGBA'), tuple(map(int, sys.argv[2:6])))))
