"""Own-colour outlines: near-black outline pixels of the piano, bench and stage legs that border only wood (or only grass) become the darkest wood (or leaf)
shade; stray grey and yellow pixels on the boards become the board colour around them. Prints JSON for the live editor;
--preview writes gen/outlines-preview.png with the changed pixels in magenta."""
import collections
import json
import sys

from PIL import Image

hx = lambda c: '%02x%02x%02x' % c[:3]  # noqa: E731
BLACK = {'141418', '171717'}
WOOD = {'e8c79a', 'c8955e', '9c6a3c', '7f4e33', '6e4526', '4e2f1f', '432a17'}
GREEN = {'c9e6a0', '9fd08a', '6fb85e', '549f4b', '3c7f3a', '2a5f2e', '1b4224'}
STRAY = {'4f4d4c', '646261', '8e8c8b', 'f9d84a', 'f4c430', 'e3b94f', 'fff1b8', 'e0a21a'}
ONLY = [(95, 95, 123, 150), (76, 126, 97, 152), (55, 152, 300, 170)]  # piano case, bench, stage legs (x0, y0, x1, y1)
CONDUCTOR = (140, 130, 180, 200)  # his black outline stays


def changes(im):
    px = im.load()
    out = []
    for y in range(1, im.height - 1):
        for x in range(1, im.width - 1):
            c = hx(px[x, y])
            if c in BLACK and (not any(a <= x < b and c0 <= y < d for a, c0, b, d in ONLY)
                               or (CONDUCTOR[0] <= x < CONDUCTOR[2] and CONDUCTOR[1] <= y < CONDUCTOR[3])):
                continue
            n = [hx(px[x + i, y + j]) for i in (-1, 0, 1) for j in (-1, 0, 1) if i or j]
            other = [v for v in n if v not in BLACK]
            if c in BLACK and len(other) >= 2:
                if all(v in WOOD for v in other):
                    out.append({'x': x, 'y': y, 'color': '#432a17'})
                elif all(v in GREEN for v in other):
                    out.append({'x': x, 'y': y, 'color': '#1b4224'})
            elif c in STRAY and sum(v in WOOD for v in n) >= 6:
                out.append({'x': x, 'y': y, 'color': '#' + collections.Counter(v for v in n if v in WOOD).most_common(1)[0][0]})
    return out


if __name__ == '__main__':
    im = Image.open(sys.argv[1]).convert('RGBA')
    ch = changes(im)
    if '--preview' in sys.argv:
        for p in ch:
            im.putpixel((p['x'], p['y']), (255, 0, 255, 255))
        im.resize((im.width * 4, im.height * 4), Image.NEAREST).save('gen/outlines-preview.png')
        print(len(ch), collections.Counter(p['color'] for p in ch))
    else:
        print(json.dumps(ch))
