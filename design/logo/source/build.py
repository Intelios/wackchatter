"""Draws everything of the logo again, out of `bubble.py` and the app's own font, and makes the app's icon of it:

    uv run --with fonttools,brotli,uharfbuzz,resvg-py,pillow design/logo/source/build.py
"""
import subprocess
import tempfile
from io import BytesIO
from pathlib import Path

import resvg_py
import uharfbuzz as hb
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from PIL import Image

from bubble import INK, LIME, SMALL, WHOLE, mark

HERE = Path(__file__).resolve().parent
KIT = HERE.parent / "kit"
ASSETS = HERE.parents[2] / "crates/app/assets"
FONT = ASSETS / "fonts/bricolage-grotesque-latin-opsz-normal.woff2"
# WackDepot's tile, on Apple's grid: 824 of 1024.
TILE = "M340 100 H684 C819 100 924 205 924 340 V684 C924 819 819 924 684 924 H340 C205 924 100 819 100 684 V340 C100 205 205 100 340 100 Z"


def svg(box, title, body):
    x, y, w, h = box
    size = f'viewBox="{x} {y} {w} {h}" width="{w}" height="{h}"'
    return f'<svg xmlns="http://www.w3.org/2000/svg" {size} role="img" aria-labelledby="title"><title id="title">{title}</title>{body}</svg>\n'


def face(color, shape=WHOLE, move=None):
    move = f' transform="{move}"' if move else ""
    return f'<path fill="{color}" fill-rule="evenodd"{move} d="{mark(shape)}"/>'


def icon(shape, down, flat=False):
    """The app's icon. WackCode's lime runs from light to dark, except where it is too small to see."""
    light = ('<defs><linearGradient id="tile" x1="0" y1="100" x2="0" y2="924" gradientUnits="userSpaceOnUse">'
             '<stop offset="0" stop-color="#cdf466"/><stop offset="1" stop-color="#b8e33c"/></linearGradient></defs>')
    tile = f'<path fill="{LIME if flat else "url(#tile)"}" d="{TILE}"/>'
    return svg((0, 0, 1024, 1024), "WackChatter", ("" if flat else light) + tile + face(INK, shape, f"translate(128 {down}) scale(3)"))


def words():
    """"Wack" and "Chatter" as outlines, how wide both are together, and how tall a capital is."""
    font = TTFont(FONT)
    at = {axis.axisTag: axis.defaultValue for axis in font["fvar"].axes}
    font = instantiateVariableFont(font, {**at, "opsz": 96, "wght": 800})
    font.flavor = None
    data = BytesIO()
    font.save(data)
    shaper, glyphs, order = hb.Font(hb.Face(data.getvalue())), font.getGlyphSet(), font.getGlyphOrder()
    buffer = hb.Buffer()
    buffer.add_str("WackChatter")
    buffer.guess_segment_properties()
    hb.shape(shaper, buffer, {"kern": True})
    parts, x = {"Wack": [], "Chatter": []}, 0
    tight = 0.004 * font["head"].unitsPerEm
    for info, place in zip(buffer.glyph_infos, buffer.glyph_positions):
        pen = SVGPathPen(glyphs, lambda n: f"{n:.1f}".rstrip("0").rstrip("."))
        glyphs[order[info.codepoint]].draw(TransformPen(pen, (1, 0, 0, -1, x + place.x_offset, 0)))
        parts["Wack" if info.cluster < 4 else "Chatter"].append(pen.getCommands())
        x += place.x_advance + tight
    return {name: "".join(paths) for name, paths in parts.items()}, x - tight, font["OS/2"].sCapHeight


def beside(name, wack, chatter, bubble):
    """The mark and the name in one line."""
    parts, wide, capital = words()
    tall = 92 / capital                      # a capital is a little more than half as tall as the body
    x, base = 252, 117 + 46                  # and stands in the middle of it
    text = "".join(f'<path fill="{color}" transform="translate({x} {base}) scale({tall:.5f})" d="{parts[part]}"/>'
                   for part, color in (("Wack", wack), ("Chatter", chatter)))
    return svg((0, 0, round(x + wide * tall + 30), 268), name, face(bubble) + text)


def picture(drawing, pixels):
    """Drawn eight times as large and brought down, so that every edge is as faint as it should be. macOS compares the
    edge of the tile with Apple's own, and puts a grey plate behind the icon where it is a little off."""
    large = pixels * 8 if pixels < 512 else pixels
    png = resvg_py.svg_to_bytes(svg_string=drawing, width=large, height=large)
    return Image.open(BytesIO(bytes(png))).convert("RGBA").resize((pixels, pixels), Image.Resampling.BOX)


def mac(whole, small):
    """The icon as a Mac wants it. 16 and 32 for screens that aren't Retina are left out: `iconutil` packs those two in
    an old way that gives them the plate too, and without them macOS makes good ones out of the others."""
    with tempfile.TemporaryDirectory() as folder:
        icons = Path(folder) / "icon.iconset"
        icons.mkdir()
        for points, scales in ((16, (2,)), (32, (2,)), (128, (1, 2)), (256, (1, 2)), (512, (1, 2))):
            for scale in scales:
                pixels = points * scale
                name = f"icon_{points}x{points}{'@2x' if scale == 2 else ''}.png"
                picture(small if pixels <= 32 else whole, pixels).save(icons / name, optimize=True)
        subprocess.run(["iconutil", "-c", "icns", "-o", ASSETS / "icon.icns", icons], check=True)


def main():
    KIT.mkdir(exist_ok=True)
    box = (0, 0, 256, 268)
    files = {
        "wackchatter-icon.svg": icon(WHOLE, 126),
        "wackchatter-icon-small.svg": icon(SMALL, 122, flat=True),
        "wackchatter-symbol-ink.svg": svg(box, "WackChatter", face(INK)),
        "wackchatter-symbol-lime.svg": svg(box, "WackChatter", face(LIME)),
        "wackchatter-symbol-black.svg": svg(box, "WackChatter", face("#000000")),
        "wackchatter-symbol-white.svg": svg(box, "WackChatter", face("#ffffff")),
        "wackchatter-horizontal-ink.svg": beside("WackChatter", INK, INK, INK),
        "wackchatter-horizontal-reversed.svg": beside("WackChatter", "#ffffff", LIME, LIME),
    }
    for name, text in files.items():
        (KIT / name).write_text(text)
    mac(files["wackchatter-icon.svg"], files["wackchatter-icon-small.svg"])
    print(len(files), "drawings and icon.icns")


if __name__ == "__main__":
    main()
