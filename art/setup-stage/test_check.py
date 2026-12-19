"""Tests for check.py and clean.py. Run: python3 art/setup-stage/test_check.py"""
import json
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

from PIL import Image  # noqa: E402

import check  # noqa: E402
import clean  # noqa: E402

PAL = check.PAL


def frame(size=(40, 52), colour=None, at=(5, 5)):
    im = Image.new("RGBA", size)
    if colour:
        im.putpixel(at, colour + (255,))
    return im


def saved(im):
    f = tempfile.NamedTemporaryFile(suffix=".png", delete=False)
    im.save(f.name)
    return f.name


def test_rejects_wrong_size():
    assert check.check_frame(saved(frame((41, 52), PAL[0])), PAL) == ["size 41x52, want 40x52"]


def test_rejects_figure_touching_top_edge():
    errs = check.check_frame(saved(frame((56, 56), PAL[0], at=(20, 0))), PAL, size=(56, 56))
    assert "touches the top edge: head cut off" in errs, errs


def test_widened_case_frame_passes_on_its_anchor():
    # CAST-16: open-case frames widened to fit the case pass when the app anchors them with the standing pose
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(os.path.join(d, "a"))
        p = os.path.join(d, "a", "open-case-5.png")
        frame((61, 56), PAL[0], at=(20, 5)).save(p)
        ok = {"a/stand-case": [56, 56, 10, 0, 30, 56, 20.0], "a/open-case-5": [61, 56, 10, 0, 50, 56, 20.0]}
        assert check.check_frame(p, PAL, size=(56, 56), boxes=ok) == []
        assert check.check_frame(p, PAL, size=(56, 56), boxes={**ok, "a/open-case-5": [61, 56, 10, 0, 50, 56, 30.0]})
        assert check.check_frame(p, PAL, size=(56, 56))  # without the boxes, the size still fails
        frame((61, 57), PAL[0]).save(p)
        assert check.check_frame(p, PAL, size=(56, 56), boxes=ok)  # taller is never fine


def test_shipped_cast_frames_pass_the_size_check():
    gen = json.load(open(check.GEN))["boxes"]
    files = [os.path.join(HERE, "final", w, f) for w in ("claude-code", "codex", "gemini-cli", "opencode", "cursor", "antigravity")
             for f in os.listdir(os.path.join(HERE, "final", w)) if f.endswith(".png")]
    errs = [(p, check.check_frame(p, PAL, size=(56, 56), boxes=gen)) for p in files]
    assert not [e for e in errs if e[1]], [(os.path.basename(p), e) for p, e in errs if e]


def test_size_none_skips_size():
    assert check.check_frame(saved(frame((48, 48), PAL[0])), PAL, size=None) == []


def test_rejects_stray_colour():
    assert check.check_frame(saved(frame(colour=(0xFF, 0x00, 0xFF))), PAL) == ["stray colour #ff00ff"]


def test_prop_missing():
    case = (0x6E, 0x45, 0x26)
    frames = [frame(colour=case), frame(), frame(colour=case)]
    assert check.held_prop_present(frames, {case}, 1) is False
    assert check.held_prop_present([frames[0], frames[2]], {case}, 1) is True


def write_manifest(layer):
    m = {"stage": {"crop2x": [0, 0, 206, 167]}, "moments": {"2": {"variants": {"ready": {"lights": [], "layers": [layer]}}}}}
    f = tempfile.NamedTemporaryFile(suffix=".json", delete=False, mode="w")
    json.dump(m, f)
    f.close()
    return f.name


def test_manifest_needs_hold():
    p = saved(frame(colour=PAL[0]))
    errs = check.check_manifest(write_manifest({"who": "codex", "motion": "open-case", "kind": "once", "x": 10, "y": 90, "frames": [p]}))
    assert any("needs a hold frame" in e for e in errs), errs


def test_manifest_missing_file():
    errs = check.check_manifest(write_manifest({"who": "codex", "motion": "walk", "kind": "loop", "x": 10, "y": 90, "frames": ["/no/such/walk-0.png"]}))
    assert "missing /no/such/walk-0.png" in errs, errs


def test_import_does_not_shadow():
    assert clean.states_build.W == 40


def test_clean_slot_size():
    base = os.path.join(HERE, "chars", "claude-code", "east.png")
    out = clean.clean(base, [base], size=(56, 56))
    assert out[0].size == (56, 56)
    assert out[0].getbbox() is not None


def test_clean_one_offset_keeps_a_crouch_on_the_floor():
    base = Image.new("RGBA", (56, 56))
    for y in range(20, 56):
        base.putpixel((28, y), PAL[y - 20] + (255,))  # a standing figure, one colour per row so one offset fits
    stand = Image.new("RGBA", (60, 76))
    stand.paste(base, (2, 10))                  # the same pose on the animation's bigger canvas
    crouch = Image.new("RGBA", (60, 76))
    crouch.paste(base.crop((0, 20, 56, 40)), (2, 10 + 26))  # head and body 6 px lower...
    crouch.paste(base.crop((0, 46, 56, 56)), (2, 10 + 46))  # ...feet where they were
    out = clean.clean(saved(base), [saved(stand), saved(crouch)], size=(56, 56), one_offset=True)
    assert out[0].getbbox()[3] == out[1].getbbox()[3] == 56, [o.getbbox() for o in out]


def test_clean_output_in_palette():
    base = os.path.join(HERE, "chars", "opencode", "east.png")
    out = clean.clean(base, [base], size=(56, 56))[0]
    assert {p[:3] for p in out.getdata() if p[3]} <= set(PAL)


def test_breathe_lowers_upper_body_by_one_pixel():
    import handmade
    im = Image.new("RGBA", (56, 56))
    im.putpixel((20, 10), PAL[0] + (255,))   # head
    im.putpixel((20, 50), PAL[1] + (255,))   # foot
    out = handmade.breathe(im)
    assert out.size == (56, 56)
    assert out.getpixel((20, 11))[:3] == PAL[0] and out.getpixel((20, 10))[3] == 0
    assert out.getpixel((20, 50))[:3] == PAL[1]


def test_turn_away_ends_on_the_mirror_with_the_head_in_place():
    import handmade
    from PIL import ImageOps
    im = Image.new("RGBA", (56, 56))
    for xy, c in (((5, 30), PAL[0]), ((6, 30), PAL[1]), ((5, 31), PAL[0])):
        im.putpixel(xy, c + (255,))
    frames = handmade.turn_away(im)
    mirrored = ImageOps.mirror(im)
    assert len(frames) == 2 and frames[0] is im
    # the mirror, moved sideways only: its pixels are the mirror's, and its head stays within half a pixel (CAST-4)
    assert frames[1].crop(frames[1].getbbox()).tobytes() == mirrored.crop(mirrored.getbbox()).tobytes()
    assert abs(handmade.head_x(frames[1]) - handmade.head_x(im)) <= 0.5


def test_dither_fade_keeps_lit_side_and_clears_faded_side():
    import service
    im = Image.new("RGBA", (40, 8), PAL[24] + (255,))   # a bright scene
    out = service.dither_fade(im, lambda x, y: 1.0 if x >= 30 else 0.0, (0x17, 0x13, 0x0F))
    assert out.getpixel((35, 4))[:3] == PAL[24]          # opacity 1: the scene
    assert out.getpixel((5, 4))[:3] == (0x17, 0x13, 0x0F)  # opacity 0: the ground


def test_dither_fade_half_is_a_pattern():
    import service
    im = Image.new("RGBA", (8, 8), PAL[24] + (255,))
    out = service.dither_fade(im, lambda x, y: 0.5, (0, 0, 0))
    kept = sum(1 for p in out.getdata() if p[:3] == PAL[24])
    assert 24 <= kept <= 40, kept  # about half, in an ordered pattern


def test_stage_frame_fills_the_window_and_fades_left():
    import service
    win = service.compose_stage("4")
    assert win.size == service.WIN
    ground = (0x17, 0x13, 0x0F)
    def share(x0, x1):  # share of pixels that are not ground in a vertical band
        px = [win.getpixel((x, y))[:3] for x in range(x0, x1, 7) for y in range(100, 700, 7)]
        return sum(p != ground for p in px) / len(px)
    assert share(900, 1100) > 0.9, share(900, 1100)    # the lit podium side is clear
    assert 0.05 < share(40, 200) < 0.5, share(40, 200)  # behind the text the stage stays faint


def test_manifest_covers_every_stage_moment_and_passes_the_check():
    import manifest
    m = manifest.build()
    want = {"0a", "0b", "0c", "2", "2a", "2b", "2c", "3", "4", "4d", "5", "5b", "5d", "5e", "6", "6b", "8a", "8b", "start"}
    assert want <= set(m["moments"]), want - set(m["moments"])
    assert set(m["moments"]["2b"]["variants"]) == {"signing-in", "installing", "cancelled", "timed-out", "not-in-plan"}
    f = tempfile.NamedTemporaryFile(suffix=".json", delete=False, mode="w", dir=HERE)
    json.dump(m, f)
    f.close()
    try:
        assert check.check_manifest(f.name) == [], check.check_manifest(f.name)
    finally:
        os.remove(f.name)


def _variants():
    import manifest
    m = manifest.build()
    return m, [(f, n, v) for f, mo in m["moments"].items() for n, v in mo["variants"].items()]


def test_manifest_conductor_layers_trim_their_own_podium():
    _, vs = _variants()
    cond = [l for _, _, v in vs for l in v["layers"] if l.get("who") == "conductor"]
    held = [l for l in cond if l.get("pose") in ("score-open", "score-shut", "baton-raised")]
    assert held and all(l["trim_bottom"] == 5 for l in held)  # their small podium is 5 rows (CON-1)
    assert all(l.get("trim_bottom") == 2 for l in cond if l not in held)


def test_manifest_layers_are_in_draw_order():
    m, _ = _variants()
    six = [l.get("prop") or l.get("who") for l in m["moments"]["6"]["variants"]["default"]["layers"]]
    assert six.index("chair") > six.index("codex"), six          # chairs stand in front of the players
    two = [l.get("prop") or l.get("who") for l in m["moments"]["2"]["variants"]["default"]["layers"]]
    assert two.index("mark") < two.index("claude-code"), two     # tape under the feet
    four = [l.get("prop") or l.get("who") for l in m["moments"]["4"]["variants"]["default"]["layers"]]
    assert four[-1] == "conductor" and four.index("podium") < four.index("conductor"), four


def test_manifest_once_motions_end_on_their_hold():
    _, vs = _variants()
    once = [l for _, _, v in vs for l in v["layers"] if l.get("kind") == "once"]
    assert once and all(l["frames"][-1] == l["hold"] for l in once), [l["hold"] for l in once if l["frames"][-1] != l["hold"]]


def test_manifest_light_states_exist():
    _, vs = _variants()
    lights = json.load(open(os.path.join(HERE, "backdrop", "lights.json")))
    bad = [(f, n, s["state"]) for f, n, v in vs for s in v["lights"] if "state" in s and s["state"] not in lights]
    assert not bad, bad


def test_backdrops_and_podium_in_palette():
    import glob
    errs = [(p, check.check_frame(p, check.BACKDROP_PAL, size=None)) for p in glob.glob(os.path.join(HERE, "backdrop", "*.png"))]
    errs.append(("podium", check.check_frame(os.path.join(HERE, "props", "podium.png"), PAL, size=None)))
    assert not [e for e in errs if e[1]], [(os.path.basename(p), e[:3]) for p, e in errs if e]


def test_order():
    assert clean.order([0, 1, 2], reverse=True) == [2, 1, 0]
    assert clean.order([0, 1, 2], loop=True) == [0, 1, 2, 1]


def test_anchors_shared_per_character_and_animation():
    ok = {"a/stand-case": [56, 56, 10, 0, 30, 56, 20.0], "a/walk-0": [56, 56, 10, 0, 30, 56, 20.0],
          "a/walk-1": [56, 56, 12, 0, 40, 56, 20.0], "p/walk-0": [56, 56, 10, 0, 30, 56, 20.0]}
    assert check.check_anchors(ok) == []
    assert check.check_anchors({**ok, "a/walk-1": [56, 56, 12, 0, 40, 56, 26.0]})  # slid in the animation
    assert check.check_anchors({**ok, "a/step-forward-0": [56, 56, 10, 0, 30, 56, 30.0]})  # jump between poses
    assert check.check_anchors({"a/walk-0": [56, 56, 10, 0, 30, 56]})  # no anchor


def test_conductor_is_drawn_in_place_on_his_small_podium():
    # CON-2: one anchor serves every conductor frame only if his own podium's bottom row sits at one x in all of them
    d = os.path.join(HERE, "final", "conductor")
    for f in sorted(os.listdir(d)):
        im = Image.open(os.path.join(d, f)).convert("RGBA")
        xs = [x for x in range(im.width) if im.getpixel((x, im.height - 1))[3]]
        assert (min(xs) + max(xs) + 1) / 2 == check.still.CONDUCTOR_X, (f, min(xs), max(xs))


def test_props_anchor_on_their_own_centre():
    # props/stand is the music stand: it must not give every prop its anchor (the podium sat 12 px right of the stills)
    boxes = {"props/stand": [48, 48, 16, 2, 36, 43, 26.0], "props/podium": [76, 31, 0, 0, 76, 31, 38.0]}
    assert check.check_anchors(boxes) == []
    assert check.check_anchors({**boxes, "props/podium": [76, 31, 0, 0, 76, 31, 26.0]})


def test_body_x_fails_when_a_pose_moves_the_head():
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(os.path.join(d, "a"))
        for name, x in (("stand-case", 20), ("walk-0", 20), ("walk-1", 24)):
            frame(colour=PAL[0], at=(x, 5)).save(os.path.join(d, "a", name + ".png"))
        assert check.check_body_x(d)
        frame(colour=PAL[0], at=(20, 5)).save(os.path.join(d, "a", "walk-1.png"))
        assert check.check_body_x(d) == []


def test_shipped_body_x():
    assert check.check_body_x(os.path.join(HERE, "final")) == []


def test_shipped_anchors():
    gen = json.load(open(os.path.join(HERE, "..", "..", "app", "src", "setupScene.gen.json")))["boxes"]
    assert check.check_anchors(gen) == []


if __name__ == "__main__":
    fails = 0
    for name, fn in sorted(globals().items()):
        if name.startswith("test_"):
            try:
                fn()
                print("ok  ", name)
            except AssertionError as e:
                fails += 1
                print("FAIL", name, e)
    print(f"{fails} failed")
    sys.exit(1 if fails else 0)


def test_band_and_team_stage_in_palette():
    # P4: the band's musicians and the team stage's conductor and note are on the Assieme palette too.
    import glob
    app = os.path.join(HERE, "..", "..", "app", "src", "assets")
    files = glob.glob(os.path.join(app, "musicians", "*", "*.png")) + glob.glob(os.path.join(app, "stage", "conductor-*.png"))
    files.append(os.path.join(app, "stage", "note.png"))
    assert len(files) > 100
    errs = [(p, check.check_frame(p, PAL, size=None)) for p in files]
    # The team stage's back wall keeps its four warm shades (shadow to spotlight): the palette has no dark grey-browns,
    # and mapped onto it the spotlight turned red-brown. Its floor, podium and curtains are on the palette.
    wall = [(0x22, 0x1E, 0x1B), (0x32, 0x25, 0x1C), (0x36, 0x2D, 0x26), (0x44, 0x36, 0x2D)]
    errs.append(("backdrop", check.check_frame(os.path.join(app, "stage", "backdrop.png"), check.BACKDROP_PAL + wall, size=None)))
    assert not [e for e in errs if e[1]], [(os.path.relpath(p, app), e[:3]) for p, e in errs if e]


def test_band_build_reproduces_the_shipped_band():
    # CONS-4: a rebuild keeps the palette pass, the mallet fix, resting-1 and the bobbing needs-you frames
    import subprocess
    states = os.path.join(HERE, "..", "band", "states")
    shipped = ["bass", "cello", "clarinet", "conductor", "flute", "pianist", "reviewer", "timpani", "trumpet", "violin"]
    with tempfile.TemporaryDirectory() as out:
        subprocess.run([sys.executable, os.path.join(states, "build.py"), "--out", out, *shipped], check=True, capture_output=True)
        diffs = []
        for name in shipped:
            built = sorted(os.listdir(os.path.join(out, name)))
            final = sorted(f for f in os.listdir(os.path.join(states, "final", name)) if f != "done.png")  # done: the Why page's pose
            assert built == final, (name, built, final)
            for f in built:
                a = Image.open(os.path.join(out, name, f)).convert("RGBA")
                b = Image.open(os.path.join(states, "final", name, f)).convert("RGBA")
                if a.size != b.size or any(x != y and (x[3] or y[3]) for x, y in zip(a.getdata(), b.getdata())):
                    diffs.append(f"{name}/{f}")
        assert diffs == [], diffs
