#!/usr/bin/env python3
"""Rebuilds the Latin fonts embedded by the iReal PNG and PDF exporters.

`render_svg` asks for `Roboto`, `sans-serif` and a serif stack. The raster and
PDF exporters cannot rely on installed fonts (there are none on WASM), so they
carry one static TrueType font for each weight and style the chart uses:

    crates/render-ireal/assets/Roboto-Regular.ttf
    crates/render-ireal/assets/Roboto-Bold.ttf
    crates/render-ireal/assets/ChordSketchChartSerif-Bold.ttf
    crates/render-ireal/assets/ChordSketchChartSerif-Italic.ttf

Each is an instance of a variable font cut down to `CODEPOINTS`. All are under
the SIL OFL 1.1; the license texts sit beside them. Source Serif 4 declares the
Reserved Font Name "Source", and a subset is a Modified Version, so the serif
instances are renamed. Roboto declares no Reserved Font Name and keeps its name.

Ligatures are left out: usvg falls back to another font for a missing
character only when both fonts give the line the same number of glyphs, so a
ligature beside Japanese text would leave the Japanese undrawn.

Other scripts and the music signs (`♭` `♮` `♯`) come from the fonts of
`chordsketch-render-pdf`, not from these files.

Usage:

    pip install fonttools brotli  # one-time
    python3 scripts/build-ireal-fonts.py

Roboto is downloaded from a pinned commit of google/fonts; pass
`--roboto PATH` to use a local copy. Source Serif 4 is read from
`design-system/fonts/`. Every input is checked against its SHA-256. The output
is deterministic for a given fontTools version.
"""

from __future__ import annotations

import argparse
import hashlib
import sys
import tempfile
import urllib.request
from pathlib import Path

from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

REPO = Path(__file__).resolve().parent.parent
OUT_DIR = REPO / "crates" / "render-ireal" / "assets"
DESIGN_FONTS = REPO / "design-system" / "fonts"

GOOGLE_FONTS_COMMIT = "1c627bfa375fc51cf86fabeca4f6e08a95f0aa5c"
ROBOTO_URL = (
    "https://raw.githubusercontent.com/google/fonts/" + GOOGLE_FONTS_COMMIT
    + "/ofl/roboto/Roboto%5Bwdth,wght%5D.ttf"
)
ROBOTO_SHA256 = "d7598e12c5dbef095ff8272cfc55da0250bd07fbdecbac8a530b9b277872a134"
SERIF_ROMAN = DESIGN_FONTS / "source-serif-4-variable-roman.woff2"
SERIF_ROMAN_SHA256 = "940a76eda1388de39d38c8e7a79bf6ea058a387faee0a9f33c8d25c6ba05e1be"
SERIF_ITALIC = DESIGN_FONTS / "source-serif-4-variable-italic.woff2"
SERIF_ITALIC_SHA256 = "9d28b5749a1ad096a295cb607c521bd1af4cd9979b6f37332daf70143149fb44"

SERIF_FAMILY = "ChordSketch Chart Serif"

CODEPOINTS = sorted(
    {
        *range(0x0020, 0x007F),
        *range(0x00A0, 0x0180),
        0x0192,
        *range(0x0218, 0x021C),
        0x02C6,
        0x02C7,
        *range(0x02D8, 0x02DE),
        *range(0x0300, 0x030D),
        0x0327,
        0x0328,
        0x0394,
        *range(0x2010, 0x2016),
        *range(0x2018, 0x201F),
        *range(0x2020, 0x2023),
        0x2026,
        0x2030,
        0x2032,
        0x2033,
        0x2039,
        0x203A,
        0x2044,
        0x20AC,
        0x2116,
        0x2122,
        0x2206,
        0x2212,
        0x25B3,
    }
)


def verified(path: Path, sha256: str) -> Path:
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest != sha256:
        sys.exit(f"{path}: sha256 {digest} does not match the pinned file")
    return path


def rename(font: TTFont, family: str, style: str) -> None:
    postscript = f"{family.replace(' ', '')}-{style}"
    names = font["name"]
    for record in list(names.names):
        if record.nameID in (1, 2, 3, 4, 6, 16, 17, 18, 21, 22, 25) or record.nameID > 255:
            names.removeNames(record.nameID)
    for name_id, value in (
        (1, family),
        (2, style),
        (3, postscript),
        (4, f"{family} {style}"),
        (6, postscript),
    ):
        names.setName(value, name_id, 3, 1, 0x409)


def set_style(font: TTFont, weight: int, italic: bool) -> None:
    bold = weight >= 700
    os2 = font["OS/2"]
    os2.usWeightClass = weight
    os2.fsSelection &= ~0b1100001
    os2.fsSelection |= (0b1 if italic else 0) | (0b100000 if bold else 0)
    if not bold and not italic:
        os2.fsSelection |= 0b1000000
    font["head"].macStyle = (0b1 if bold else 0) | (0b10 if italic else 0)


def build(source: Path, dest: Path, axes: dict[str, int], family: str, style: str) -> None:
    font = TTFont(source, recalcTimestamp=False)
    font.flavor = None
    font = instancer.instantiateVariableFont(font, axes)
    options = Options()
    options.layout_features = ["kern", "locl", "mark", "mkmk"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    options.hinting = False
    options.drop_tables += ["STAT"]
    options.recalc_timestamp = False
    subsetter = Subsetter(options)
    subsetter.populate(unicodes=CODEPOINTS)
    subsetter.subset(font)
    rename(font, family, style)
    set_style(font, axes["wght"], style == "Italic")
    font.save(dest)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--roboto", type=Path, help="local copy of the upstream Roboto variable font")
    args = parser.parse_args()
    serif_roman = verified(SERIF_ROMAN, SERIF_ROMAN_SHA256)
    serif_italic = verified(SERIF_ITALIC, SERIF_ITALIC_SHA256)
    with tempfile.TemporaryDirectory() as tmp:
        roboto = args.roboto
        if roboto is None:
            roboto = Path(tmp) / "Roboto.ttf"
            with urllib.request.urlopen(ROBOTO_URL, timeout=120) as resp:
                roboto.write_bytes(resp.read())
        verified(roboto, ROBOTO_SHA256)
        fonts = (
            (roboto, {"wght": 400, "wdth": 100}, "Roboto", "Regular"),
            (roboto, {"wght": 700, "wdth": 100}, "Roboto", "Bold"),
            (serif_roman, {"wght": 700, "opsz": 20}, SERIF_FAMILY, "Bold"),
            (serif_italic, {"wght": 400, "opsz": 12}, SERIF_FAMILY, "Italic"),
        )
        for source, axes, family, style in fonts:
            dest = OUT_DIR / f"{family.replace(' ', '')}-{style}.ttf"
            build(source, dest, axes, family, style)
            print(f"{dest.relative_to(REPO)}: {dest.stat().st_size} bytes")


if __name__ == "__main__":
    main()
