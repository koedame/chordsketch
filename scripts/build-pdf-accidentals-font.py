#!/usr/bin/env python3
"""Rebuilds the accidentals fonts embedded by the PDF renderer.

The PDF renderer typesets the accidentals of chord names as `♭` (U+266D),
`♮` (U+266E) and `♯` (U+266F). Neither the built-in Helvetica nor the bundled
CJK subset (`NotoSansCJK-subset.otf`) has them, so each weight gets its own
font holding only these three glyphs (plus `.notdef`):

    crates/render-pdf/assets/NotoSansJP-Accidentals-Regular.otf
    crates/render-pdf/assets/NotoSansJP-Accidentals-Bold.otf

They are subsets of Noto Sans JP 2.004 (SIL OFL 1.1, the same upstream as the
CJK subset). Upstream draws these glyphs centred in a full 1000-unit em box
for use between ideographs; next to Latin chord letters that reads as a wide
gap, so each glyph is moved to a small left side bearing and given an advance
of its outline width plus a margin on both sides.

Usage:

    pip install fonttools  # one-time
    python3 scripts/build-pdf-accidentals-font.py

The script downloads the two pinned upstream files (checked against
`SOURCES`) into a temporary directory; pass `--source-dir DIR` to use local
copies named `NotoSansJP-Regular.otf` / `NotoSansJP-Bold.otf` instead. The
output is deterministic for a given fontTools version.
"""

from __future__ import annotations

import argparse
import hashlib
import sys
import tempfile
import urllib.request
from pathlib import Path

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.pens.transformPen import TransformPen
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont

REPO = Path(__file__).resolve().parent.parent
OUT_DIR = REPO / "crates" / "render-pdf" / "assets"

PINNED_TAG = "Sans2.004"
URL = (
    "https://github.com/notofonts/noto-cjk/raw/" + PINNED_TAG
    + "/Sans/SubsetOTF/JP/NotoSansJP-{weight}.otf"
)
SOURCES = {
    "Regular": "dff723ba59d57d136764a04b9b2d03205544f7cd785a711442d6d2d085ac5073",
    "Bold": "1b0edfb500b73a4fa8a4fcaae1bbbd403994e08e73e3e0da37e70d3853f42c5f",
}
CODEPOINTS = (0x266D, 0x266E, 0x266F)
SIDE_BEARING_UNITS = 30
NOTDEF_ADVANCE_UNITS = 500


def fetch(weight: str, source_dir: Path | None, tmp: Path) -> Path:
    if source_dir is not None:
        path = source_dir / f"NotoSansJP-{weight}.otf"
    else:
        path = tmp / f"NotoSansJP-{weight}.otf"
        with urllib.request.urlopen(URL.format(weight=weight), timeout=120) as resp:
            path.write_bytes(resp.read())
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest != SOURCES[weight]:
        sys.exit(f"{path}: sha256 {digest} does not match the pinned {PINNED_TAG} file")
    return path


def tighten_advances(font: TTFont) -> None:
    glyph_set = font.getGlyphSet()
    char_strings = font["CFF "].cff.topDictIndex[0].CharStrings
    for code in CODEPOINTS:
        name = font.getBestCmap()[code]
        bounds = BoundsPen(glyph_set)
        glyph_set[name].draw(bounds)
        x_min, _, x_max, _ = bounds.bounds
        advance = round(x_max - x_min) + 2 * SIDE_BEARING_UNITS
        pen = T2CharStringPen(advance, glyph_set)
        glyph_set[name].draw(TransformPen(pen, (1, 0, 0, 1, SIDE_BEARING_UNITS - x_min, 0)))
        old = char_strings[name]
        new = pen.getCharString(private=old.private, globalSubrs=old.globalSubrs)
        new.private = old.private
        new.globalSubrs = old.globalSubrs
        char_strings[name] = new
        font["hmtx"][name] = (advance, SIDE_BEARING_UNITS)
    font["hmtx"][".notdef"] = (NOTDEF_ADVANCE_UNITS, font["hmtx"][".notdef"][1])


def build(source: Path, dest: Path) -> None:
    options = Options()
    options.layout_features = []
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.hinting = False
    options.desubroutinize = True
    font = TTFont(source)
    subsetter = Subsetter(options)
    subsetter.populate(unicodes=CODEPOINTS)
    subsetter.subset(font)
    tighten_advances(font)
    font.save(dest)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--source-dir", type=Path, help="directory holding the two upstream .otf files")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        for weight in SOURCES:
            src = fetch(weight, args.source_dir, Path(tmp))
            dest = OUT_DIR / f"NotoSansJP-Accidentals-{weight}.otf"
            build(src, dest)
            print(f"{dest.relative_to(REPO)}: {dest.stat().st_size} bytes")


if __name__ == "__main__":
    main()
