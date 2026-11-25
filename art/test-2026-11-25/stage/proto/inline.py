"""Make a prototype self-contained: inline every image it loads as window.ART. Usage: inline.py stage-v3"""
import base64, json, pathlib, sys

HERE = pathlib.Path(__file__).parent
name = sys.argv[1]
keys = ["../stage-a.png", "../note.png", *[f"../cond-{i}.png" for i in range(8)]]
keys += [f"../../states/final/{a}/playing-{i}.png"
         for a in ("reviewer", "violin", "pianist", "cello", "timpani", "bass") for i in range(6)]
art = {k: "data:image/png;base64," + base64.b64encode((HERE / k).read_bytes()).decode() for k in keys}
src = (HERE / f"{name}.src.html").read_text()
assert src.count("<script>") == 1
(HERE / f"{name}.html").write_text(src.replace("<script>", f"<script>\nwindow.ART = {json.dumps(art)};", 1))
print(f"{name}.html", len(art), "images")
