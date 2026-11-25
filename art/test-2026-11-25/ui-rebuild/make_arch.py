"""Compose a 1x proscenium frame (gold arch top + pillar/curtain sides) from the approved theatre scene.
Usage: make_arch.py W H out.png"""
import sys
from PIL import Image
W, H, out = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
sc = Image.open('scenes/4-grand-theatre-close.png').convert('RGBA')
T, S = 18, 50                      # top gold band rows, side width
frame = Image.new('RGBA', (W, H), (0, 0, 0, 0))
# sides: corner rows 0..T, then tile plain pillar/curtain rows 72..112
def side(x0):
    col = Image.new('RGBA', (S, H), (0, 0, 0, 0))
    col.paste(sc.crop((x0, 0, x0 + S, 72)), (0, 0))
    y = 72
    while y < H:
        col.paste(sc.crop((x0, 72, x0 + S, 112)), (0, y)); y += 40
    return col
frame.paste(side(0), (0, 0)); frame.paste(side(344 - S), (W - S, 0))
# top band: filler column x=80, centre ornament 120..224
fill = sc.crop((80, 0, 81, T))
for x in range(S, W - S):
    frame.paste(fill, (x, 0))
orn = sc.crop((120, 0, 224, T))
frame.paste(orn, ((W - orn.width) // 2, 0))
# transparent interior below the band, between the sides
for x in range(S, W - S):
    for y in range(T, H):
        frame.putpixel((x, y), (0, 0, 0, 0))
BACK = {(43, 42, 40), (23, 23, 23)}
px = frame.load()
for x in range(W):
    for y in range(H):
        if px[x, y][:3] in BACK:
            px[x, y] = (0, 0, 0, 0)
frame.save(out)
