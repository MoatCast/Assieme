"""Renders today's planner (art/musicians.py, light theme colours from app/src/tokens.css) as a 1x strip: play 1, play 2, rest, needs you."""
import sys
sys.path.insert(0, '..')
from PIL import Image
import musicians

COL = {'D': '#14227a', 'L': '#a9b8ff', 'M': '#2747d9', 'C': '#6f88f2', 'K': '#e2b567', 'B': '#b07e43',
       'W': '#9aa6bb', 'E': '#17253f', 'R': '#c8432b'}
s = musicians.SPRITES['piano']
frames = [s['play'][0], s['play'][1], s['rest'], s['hand']]
W, H = musicians.WIDTH, musicians.HEIGHT
out = Image.new('RGBA', (W * len(frames), H))
for i, g in enumerate(frames):
    for y, row in enumerate(g):
        for x, ch in enumerate(row):
            if ch in COL:
                out.putpixel((i * W + x, y), tuple(int(COL[ch][j:j + 2], 16) for j in (1, 3, 5)) + (255,))
out.save('today-planner-1x.png')
