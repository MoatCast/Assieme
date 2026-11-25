"""Download a musician's states and playing loop from PixelLab and draw a review sheet.

Usage: fetch.py <name> <idle_id> <resting_id> <needs_id> <stopped_id> <anim_url_with_{i}> <n_frames>
An id or url may be "-" to skip it; a file path (art/.../x.png) is copied instead of downloaded.
"""
import sys, os, shutil, urllib.request
from PIL import Image

U = "https://backblaze.pixellab.ai/file/pixellab-characters/ed5c8dbf-c814-437b-a835-bf018025ede5/{}/rotations/east.png"
HERE = os.path.dirname(os.path.abspath(__file__))


def get(src, dst):
    if os.path.exists(src):
        if os.path.abspath(src) != os.path.abspath(dst):
            shutil.copy(src, dst)
    else:
        url = src if src.startswith("http") else U.format(src)
        req = urllib.request.Request(url, headers={"User-Agent": "curl/8"})  # default urllib agent gets 403
        open(dst, "wb").write(urllib.request.urlopen(req).read())


name, idle, rest, needs, stop, anim, n = sys.argv[1:8]
d = os.path.join(HERE, name)
os.makedirs(d, exist_ok=True)
cells = []
for label, src in (("idle", idle), ("resting", rest), ("needs-you", needs), ("stopped", stop)):
    if src != "-":
        get(src, f"{d}/{label}.png")
        cells.append((label, f"{d}/{label}.png"))
if anim != "-":
    for i in range(int(n)):
        get(anim.replace("{i}", str(i)), f"{d}/loop-{i}.png")
        cells.append((f"loop {i}", f"{d}/loop-{i}.png"))

ims = [(l, Image.open(p).convert("RGBA")) for l, p in cells]
cw = max(im.width for _, im in ims) * 3 + 16
ch = max(im.height for _, im in ims) * 3
sheet = Image.new("RGBA", (cw * len(ims) + 16, ch + 120), "#17130F")
for k, (l, im) in enumerate(ims):
    big = im.resize((im.width * 3, im.height * 3), Image.NEAREST)
    x = 16 + k * cw
    sheet.alpha_composite(big, (x, ch - big.height + 8))
    sheet.alpha_composite(im, (x + 20, ch + 40 + 56 - im.height))
sheet.save(f"{d}/{name}-states.png")
print(f"{d}/{name}-states.png", [l for l, _ in ims])
