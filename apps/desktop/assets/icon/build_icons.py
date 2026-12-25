"""Draws the Perfect SDR icon. Needs: pip install fonttools resvg-py pillow, and Roboto 500.ttf, 800.ttf beside this file."""
import io
import json
from pathlib import Path
import resvg_py
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from PIL import Image

HERE = Path(__file__).parent
OUT = HERE / "out"
BACK, TEXT = "#1e1e1e", "#ffffff"


def word(text, font, x0, x1, bottom=None, top=None):
    """Text as one path, fitted between x0 and x1. Returns path, top, bottom."""
    f = TTFont(HERE / font)
    glyphs, cmap = f.getGlyphSet(), f.getBestCmap()
    names, pos, x = [cmap[ord(c)] for c in text], [], 0
    for n in names:
        pos.append(x)
        x += glyphs[n].width
    box = BoundsPen(glyphs)
    for n, p in zip(names, pos):
        glyphs[n].draw(TransformPen(box, (1, 0, 0, 1, p, 0)))
    l, b, r, t = box.bounds
    k = (x1 - x0) / (r - l)
    base = bottom + b * k if bottom is not None else top + t * k
    pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.1f}".rstrip("0").rstrip("."))
    for n, p in zip(names, pos):
        glyphs[n].draw(TransformPen(pen, (k, 0, 0, -k, x0 + (p - l) * k, base)))
    return pen.getCommands(), base - t * k, base - b * k


def svg(small=False, margin=0, back=BACK, square=False):
    s = 1024 - 2 * margin
    m = margin + s * (.09 if small else .125)
    if small:
        d, t, b = word("SDR", "800.ttf", m, 1024 - m, top=0)
        paths = [(d, 512 - (t + b) / 2)]
    else:
        gap = s * .085
        a, at, ab = word("Perfect", "500.ttf", m, 1024 - m, top=0)
        d, dt, db = word("SDR", "800.ttf", m, 1024 - m, top=ab + gap)
        y = 512 - (at + db) / 2
        paths = [(a, y), (d, y)]
    body = "".join(f'<path transform="translate(0 {y:.1f})" fill="{TEXT}" d="{d}"/>' for d, y in paths)
    corner = 0 if square else s * .2
    shape = f'<rect x="{margin}" y="{margin}" width="{s}" height="{s}" rx="{corner:.0f}" fill="{back}"/>'
    ground = shape if back else ""
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><title>Perfect SDR</title>'
            f'{ground}{body}</svg>')


def png(source, size):
    return Image.open(io.BytesIO(bytes(resvg_py.svg_to_bytes(svg_string=source, width=size, height=size)))).convert("RGBA")


def ios():
    """The icon set of the iPhone and iPad. The system rounds the corners and makes all smaller sizes."""
    folder = OUT / "ios" / "Assets.xcassets" / "AppIcon.appiconset"
    folder.mkdir(parents=True, exist_ok=True)
    information = {"info": {"author": "xcode", "version": 1}}
    (folder.parent / "Contents.json").write_text(json.dumps(information, indent=2) + "\n")
    # App Store Connect refuses a normal icon with an alpha channel. Dark has to be transparent, because the system
    # puts its own background behind it, and tinted has to be gray, because the system colors it.
    png(svg(square=True), 1024).convert("RGB").save(folder / "light.png")
    png(svg(back=None), 1024).save(folder / "dark.png")
    png(svg(back="#000000", square=True), 1024).convert("L").save(folder / "tinted.png")
    images = []
    for name in ("light", "dark", "tinted"):
        image = {"filename": f"{name}.png", "idiom": "universal", "platform": "ios", "size": "1024x1024"}
        if name != "light":
            image["appearances"] = [{"appearance": "luminosity", "value": name}]
        images.append(image)
    (folder / "Contents.json").write_text(json.dumps({"images": images} | information, indent=2) + "\n")


def main():
    big, small, mac, macs = svg(), svg(True), svg(margin=100), svg(True, 100)
    for d in ("linux", "windows", "macos"):
        (OUT / d).mkdir(parents=True, exist_ok=True)
    (OUT / "perfect-sdr.svg").write_text(big)
    (OUT / "perfect-sdr-small.svg").write_text(small)
    pick = lambda n, b, s: png(b if n >= 48 else s, n)
    for n in (16, 22, 24, 32, 48, 64, 128, 256, 512, 1024):
        pick(n, big, small).save(OUT / "linux" / f"{n}.png")
    ico = [pick(n, big, small) for n in (256, 128, 64, 48, 32, 24, 16)]
    ico[0].save(OUT / "windows" / "perfect-sdr.ico", sizes=[i.size for i in ico], append_images=ico[1:])
    icns = [pick(n, mac, macs) for n in (1024, 512, 256, 128, 64, 32, 16)]
    icns[0].save(OUT / "macos" / "perfect-sdr.icns", append_images=icns[1:])
    icns[0].save(OUT / "macos" / "1024.png")
    ios()


main()
