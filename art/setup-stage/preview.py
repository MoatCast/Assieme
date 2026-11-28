"""Preview a character's motions: one row per motion (sheet/motions/<who>.png, 3x) and a GIF per motion
(sheet/motions/<who>-<motion>.gif, 2x, on the stage colour). python3 art/setup-stage/preview.py <who>..."""
import glob, os, re, sys
from PIL import Image
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "sheet", "motions")
G = (23, 19, 15, 255)
os.makedirs(OUT, exist_ok=True)
for who in sys.argv[1:]:
    motions = {}
    for p in glob.glob(os.path.join(HERE, "final", who, "*-[0-9]*.png")):
        m = re.match(r"(.+)-(\d+)\.png$", os.path.basename(p))
        motions.setdefault(m.group(1), []).append((int(m.group(2)), p))
    rows = []
    for name in sorted(motions):
        fr = [Image.open(p).convert("RGBA") for _, p in sorted(motions[name])]
        rows.append(fr)
        gif = [Image.alpha_composite(Image.new("RGBA", f.size, G), f).resize((112, 112), Image.NEAREST).convert("P", palette=Image.ADAPTIVE) for f in fr]
        gif[0].save(os.path.join(OUT, f"{who}-{name}.gif"), save_all=True, append_images=gif[1:], duration=150, loop=0)
    w = max(len(r) for r in rows) * 56
    sheet = Image.new("RGBA", (w, 56 * len(rows)), G)
    for y, r in enumerate(rows):
        for x, f in enumerate(r):
            sheet.paste(f, (x * 56, y * 56), f)
    sheet.resize((sheet.width * 3, sheet.height * 3), Image.NEAREST).save(os.path.join(OUT, f"{who}.png"))
    print(who, sorted(motions))
