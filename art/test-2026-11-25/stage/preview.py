"""Preview a still with the Paper text drawn on (names and counts), for checking only."""
import json, sys
from PIL import Image, ImageDraw
src, out = sys.argv[1], sys.argv[2]
im = Image.open(src).convert("RGBA"); d = ImageDraw.Draw(im); o = json.load(open("stage-map-overlay.json"))
for n in o["names"]:
    w = len(n["text"]) * 6 + 8
    d.rounded_rectangle((n["x"] - w // 2, n["y"] - 14, n["x"] + w // 2, n["y"]), 4, fill=(23, 19, 15, 210))
    d.text((n["x"] - w // 2 + 4, n["y"] - 13), n["text"], fill=(241, 231, 214))
for p in o["pills"]:
    w = len(p["text"]) * 6 + 10
    d.rounded_rectangle((p["x"] - w // 2, p["y"] - 7, p["x"] + w // 2, p["y"] + 7), 7, fill=(31, 38, 48) if p["held"] else (45, 37, 30))
    d.text((p["x"] - w // 2 + 5, p["y"] - 6), p["text"], fill=(157, 184, 224) if p["held"] else (255, 217, 160))
im.save(out)
