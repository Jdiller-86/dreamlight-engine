"""Optional. Regenerate Studio Sans from the Inter variable face with fonttools."""
import argparse
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

parser = argparse.ArgumentParser()
parser.add_argument("inter", help="Inter[opsz,wght].ttf from the OFL edition of Google Fonts")
source = Path(parser.parse_args().inter)
face = instantiateVariableFont(TTFont(source), {"wght": 425, "opsz": 14})
# Inter assigns private codepoints to alternate forms. Reserve this area for UI icons.
for table in face["cmap"].tables:
    if table.isUnicode():
        for cp in list(table.cmap):
            if 0xE000 <= cp <= 0xF8FF:
                del table.cmap[cp]
for rec in face["name"].names:
    if rec.nameID in (1, 3, 4, 6, 16, 17):
        label = {1: "Studio Sans", 3: "StudioSans425", 4: "Studio Sans Regular",
                 6: "StudioSans-Regular", 16: "Studio Sans", 17: "Regular"}[rec.nameID]
        rec.string = label.encode(rec.getEncoding())
face.save(Path(__file__).resolve().parents[1] / "resources/Studio.ttf")
