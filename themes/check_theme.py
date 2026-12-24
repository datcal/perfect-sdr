#!/usr/bin/env python3
"""Check Perfect SDR theme files: python3 check_theme.py *.toml   (needs Python 3.11, nothing else)

Errors are values the app would replace with the default. Warnings are about readability.
"""
import re, sys, tomllib
from pathlib import Path

STYLES = {"signal": ["trace", "glow", "ridge", "bars", "filled", "colored"], "meter": ["bar", "needle", "segments", "arc"],
          "digits": ["plain", "tiles", "seven_segment"], "buttons": ["flat", "lamp"],
          "frame": ["none", "wood", "stripes"], "texture": ["none", "brushed"]}
RANGES = {("font", "size"): (12, 16), ("font", "numbers_size"): (28, 44), ("font", "numbers_weight"): (100, 900),
          ("shape", "radius"): (0, 12), ("shape", "button_radius"): (0, 22)}
# text color, background, smallest contrast
PAIRS = [(t, b, 4.5) for t in ("text", "text_dim", "text_soft", "text_strong") for b in ("panel", "header", "section", "row_selected")]
PAIRS += [("text", "popup", 4.5), ("text", "button", 4.5), ("text", "button_hover", 4.5), ("text", "button_lit", 4.5),
          ("text", "input", 4.5), ("text_faint", "panel", 4.5), ("selected_text", "selected", 4.5), ("accent_text", "accent", 4.5),
          ("transmit_text", "transmit_panel", 4.5), ("text_strong", "transmit", 4.5), ("slider", "panel", 3)]
HEX = re.compile(r"#[0-9a-fA-F]{6}\Z")


def rgb(c):
    return [int(c[i:i + 2], 16) for i in (1, 3, 5)]


def light(c):
    r, g, b = [(v / 255 / 12.92 if v / 255 <= .04045 else ((v / 255 + .055) / 1.055) ** 2.4) for v in rgb(c)]
    return .2126 * r + .7152 * g + .0722 * b


def contrast(a, b):
    x, y = sorted((light(a), light(b)), reverse=True)
    return (x + .05) / (y + .05)


def lab(c):
    r, g, b = [(v / 255 / 12.92 if v / 255 <= .04045 else ((v / 255 + .055) / 1.055) ** 2.4) for v in rgb(c)]
    x, y, z = (.4124 * r + .3576 * g + .1805 * b) / .9505, .2126 * r + .7152 * g + .0722 * b, (.0193 * r + .1192 * g + .9505 * b) / 1.089
    f = [v ** (1 / 3) if v > .008856 else 7.787 * v + 16 / 116 for v in (x, y, z)]
    return 116 * f[1] - 16, 500 * (f[0] - f[1]), 200 * (f[1] - f[2])


def apart(a, b):
    return sum((p - q) ** 2 for p, q in zip(lab(a), lab(b))) ** .5


def merge(base, top):
    out = dict(base)
    for k, v in top.items():
        out[k] = merge(base[k], v) if isinstance(v, dict) and isinstance(base.get(k), dict) else v
    return out


def main(paths):
    here = Path(__file__).parent
    themes = {}
    for p in {*here.glob("*.toml"), *map(Path, paths)}:
        try:
            t = tomllib.loads(p.read_text())
            themes[t.get("name", p.stem)] = t
        except tomllib.TOMLDecodeError as e:
            sys.exit(f"{p}: {e}")
    default, bad = themes["Graphite"], 0
    for p in map(Path, paths):
        t = tomllib.loads(p.read_text())
        err, warn = [], []
        chain, parent = [t], t.get("extends")
        while parent and parent not in [c.get("name") for c in chain]:
            if parent not in themes:
                err.append(f'extends: no theme named "{parent}"')
                break
            chain.append(themes[parent])
            parent = themes[parent].get("extends")
        for key, val in t.items():
            if key not in default and key != "extends":
                err.append(f"{key}: unknown")
            elif isinstance(default.get(key), dict):
                err += [f"{key}.{k}: unknown" for k in val if k not in default[key]]
        full = default
        for c in reversed(chain):
            full = merge(full, c)
        for sec in ("color", "map", "meter"):
            err += [f"{sec}.{k}: not a #rrggbb color" for k, v in full[sec].items() if not HEX.match(str(v))]
        for k, allowed in STYLES.items():
            if full["style"][k] not in allowed:
                err.append(f"style.{k}: use one of {', '.join(allowed)}")
        for (sec, k), (lo, hi) in RANGES.items():
            if not lo <= full[sec][k] <= hi:
                err.append(f"{sec}.{k}: use {lo} to {hi}")
        steps = full["waterfall"]["palette"]
        if len(steps) < 2 or steps[0][0] != 0 or steps[-1][0] != 1 or [s[0] for s in steps] != sorted(s[0] for s in steps):
            err.append("waterfall.palette: start at 0.0, end at 1.0, in rising order")
        if len(full["radio"]["colors"]) != 4:
            err.append("radio.colors: four colors are needed")
        if len(full["frame"]["colors"]) != 3:
            err.append("frame.colors: three colors are needed")
        if not err:
            c = full["color"]
            for a, b, least in PAIRS:
                if contrast(c[a], c[b]) < least:
                    warn.append(f"{a} on {b}: contrast {contrast(c[a], c[b]):.1f}, better {least} or more")
            r = full["radio"]["colors"]
            for i, a in enumerate(r):
                if apart(a, c["transmit"]) < 30:
                    warn.append(f"radio {i + 1} looks like transmit")
                if contrast(a, full["signal"]["background"]) < 4.5:
                    warn.append(f"radio {i + 1} is hard to see in the spectrum")
                warn += [f"radio {i + 1} and {j + 1} look alike" for j in range(i + 1, 4) if apart(a, r[j]) < 20]
        print(f"{p.name}: {'ok' if not err and not warn else ''}")
        for e in err:
            print("  error  ", e)
        for w in warn:
            print("  warning", w)
        bad += bool(err)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
