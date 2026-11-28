"""Download each animation in anims.tsv from its PixelLab character and clean it into final/<who>/<motion>-<n>.png.

python3 art/setup-stage/fetch_anims.py [who ...]
anims.tsv rows: who, motion, kind (loop|cycle|once), character id, animation group id.
The frames are matched onto the motion's start pose (stand-case for walks), cut to the 56x56 slot
and mapped onto the band palette by clean.py. A loop is written forward and back.
"""
import io, json, os, re, sys, urllib.request, zipfile
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import clean

START = {"open-case": "stand-case", "turn-away": "stand-case", "walk": "stand-case", "check-watch": "stand-case",
         "tune": "tune", "throw-switches": "at-board", "lift-crate": "crate", "carry-chairs": "carry-chairs",
         "set-chair": "carry-chairs", "uncover": "hold-sheet", "shrug": "stand", "idle": "stand"}


def frames_for(char_id, motion):
    """The east frames of the character's animation named `motion` (the zip names animations by display name)."""
    raw = urllib.request.urlopen(f"https://api.pixellab.ai/mcp/characters/{char_id}/download").read()
    z = zipfile.ZipFile(io.BytesIO(raw))
    return z, sorted(n for n in z.namelist() if f"/animations/{motion}/east/" in n and n.endswith(".png"))


if __name__ == "__main__":
    only = set(sys.argv[1:])
    for line in open(os.path.join(HERE, "anims.tsv")):
        if not line.strip():
            continue
        who, motion, kind, char_id, group = line.split()
        if only and who not in only:
            continue
        z, names = frames_for(char_id, motion)
        if not names:
            print(f"MISSING {who} {motion}: no animation named {motion} on {char_id}")
            continue
        tmp = os.path.join("/tmp/claude-501/anim", who, motion)
        os.makedirs(tmp, exist_ok=True)
        srcs = []
        for i, n in enumerate(names):
            p = os.path.join(tmp, f"{i:03d}.png")
            open(p, "wb").write(z.read(n))
            srcs.append(p)
        base = os.path.join(HERE, "final", who, START.get(motion, "stand-case") + ".png")
        if not os.path.exists(base):  # the stagehand has no case: his standing pose is "stand"
            base = os.path.join(HERE, "final", who, "stand.png")
        if who == "stagehand":  # redrawn 28 Nov without the palette: match() compares exact colours, so match on his raw view
            base = os.path.join(HERE, "chars", who, "east.png")
        d = os.path.join(HERE, "final", who)
        motion = re.sub(r"-v\d+$", "", motion)  # a redone animation ("walk-v2") replaces the motion it redoes
        for old in [f for f in os.listdir(d) if re.match(re.escape(motion) + r"-\d+\.png$", f)]:
            os.remove(os.path.join(d, old))
        if kind == "cycle":  # a walk: forward only; the last frame was aimed back at the first, so drop it
            srcs = srcs[:-1]
        out = clean.clean(base, srcs, loop=kind == "loop", size=(56, 56), one_offset=True)
        for n, im in enumerate(out):
            im.save(os.path.join(d, f"{motion}-{n}.png"))
        print(f"{who}/{motion}: {len(srcs)} source frames -> {len(out)}")
