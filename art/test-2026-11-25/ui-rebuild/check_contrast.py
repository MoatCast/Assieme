"""WCAG contrast and coral-distance check for a look variation.

Usage: check_contrast.py <variation.json> | --self-test
JSON: {"pairs": [["#fg", "#bg", "label", "normal"|"large"], ...], "coral": "#hex", "accents": ["#hex", ...]}
"""
import colorsys
import json
import sys


def rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))


def lum(h):
    c = [x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in rgb(h)]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def ratio(fg, bg):
    a, b = sorted((lum(fg), lum(bg)), reverse=True)
    return (a + 0.05) / (b + 0.05)


def hue_gap(a, b):
    ha = colorsys.rgb_to_hsv(*rgb(a))[0] * 360
    hb = colorsys.rgb_to_hsv(*rgb(b))[0] * 360
    d = abs(ha - hb) % 360
    return min(d, 360 - d)


def check(spec):
    ok = True
    for fg, bg, label, size in spec["pairs"]:
        r = ratio(fg, bg)
        need = 3.0 if size == "large" else 4.5
        good = r >= need
        ok &= good
        print(f"{'PASS' if good else 'FAIL'} {r:5.2f} (need {need}) {label}: {fg} on {bg}")
    for acc in spec.get("accents", []):
        g = hue_gap(acc, spec["coral"])
        good = g > 30
        ok &= good
        print(f"{'PASS' if good else 'FAIL'} hue gap {g:5.1f}° accent {acc} vs coral {spec['coral']}")
    return ok


def self_test():
    assert abs(ratio("#000000", "#FFFFFF") - 21.0) < 0.01
    assert ratio("#777777", "#FFFFFF") < 4.5
    assert hue_gap("#E0634B", "#5DB27E") > 30  # amber #D9A441 is only ~30° from coral
    assert hue_gap("#E0634B", "#E06A50") < 30
    print("PASS self-test")
    return True


if __name__ == "__main__":
    if sys.argv[1] == "--self-test":
        ok = self_test()
    else:
        ok = check(json.load(open(sys.argv[1])))
    sys.exit(0 if ok else 1)
