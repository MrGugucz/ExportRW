"""Sestaví ikonu ExportRW ze SVG návrhů.

Použití (ve virtuálním prostředí s `pip install resvg-py pillow`):

    python sestav_ico.py <složka icon> <výstupní složka> [varianta [soubor.ico]]

- do výstupní složky uloží kontaktní list `sheet.png` (16–48 px zvětšené po pixelech)
  a náhledy `varianta-N-256.png`,
- obnoví kopii SVG vloženou v `nahled.html`,
- je-li zadaná varianta (např. `varianta-4`), sestaví `exportrw.ico` (nebo zadaný soubor) s velikostmi
  16, 24, 32, 48, 64, 128 a 256 px (každá jako PNG uvnitř ICO). Pro 16 px se použije
  ručně laděný `<varianta>-maly.svg`, pokud existuje.
"""
import io
import json
import re
import sys
from pathlib import Path

import resvg_py
from PIL import Image

ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]


def render(svg_path: Path, size: int) -> Image.Image:
    data = resvg_py.svg_to_bytes(svg_path=str(svg_path), width=size, height=size)
    return Image.open(io.BytesIO(bytes(data))).convert("RGBA")


def best_svg(icon_dir: Path, name: str, size: int) -> Path:
    """Pro 16 px použij zjednodušenou verzi, pokud existuje."""
    small = icon_dir / f"{name}-maly.svg"
    if size <= 16 and small.exists():
        return small
    return icon_dir / f"{name}.svg"


def variant_names(icon_dir: Path) -> list[str]:
    return sorted(p.stem for p in icon_dir.glob("varianta-*.svg") if not p.stem.endswith("-maly"))


def contact_sheet(icon_dir: Path, out: Path) -> None:
    names = variant_names(icon_dir)
    sizes = [16, 24, 32, 48]
    zoom = 6
    cell = 48 * zoom + 20
    bgs = [(243, 243, 243), (32, 32, 32)]
    sheet = Image.new("RGB", (len(sizes) * cell + 40, len(names) * len(bgs) * cell + 40), (128, 128, 128))
    row = 0
    for name in names:
        for bg in bgs:
            for col, s in enumerate(sizes):
                im = render(best_svg(icon_dir, name, s), s)
                tile = Image.new("RGB", (s, s), bg)
                tile.paste(im, (0, 0), im)
                tile = tile.resize((s * zoom, s * zoom), Image.NEAREST)
                x, y = 20 + col * cell, 20 + row * cell
                sheet.paste(Image.new("RGB", (cell - 10, cell - 10), bg), (x, y))
                sheet.paste(tile, (x + 5, y + 5))
            row += 1
    sheet.save(out)


def update_preview(icon_dir: Path) -> None:
    html_path = icon_dir / "nahled.html"
    svgs = {p.name: p.read_text(encoding="utf-8") for p in sorted(icon_dir.glob("varianta-*.svg"))}
    block = "// <svg-data>\nconst SVG = " + json.dumps(svgs, ensure_ascii=False, indent=1) + ";\n// </svg-data>"
    html = html_path.read_text(encoding="utf-8")
    html, n = re.subn(r"// <svg-data>.*?// </svg-data>", lambda _: block, html, flags=re.S)
    if n != 1:
        raise SystemExit("v nahled.html chybí značky <svg-data>")
    html_path.write_text(html, encoding="utf-8", newline="\n")


def build_ico(icon_dir: Path, name: str, out: Path) -> None:
    imgs = {s: render(best_svg(icon_dir, name, s), s) for s in ICO_SIZES}
    imgs[256].save(out, format="ICO", sizes=[(s, s) for s in ICO_SIZES],
                   append_images=[imgs[s] for s in ICO_SIZES if s != 256])


if __name__ == "__main__":
    icon_dir = Path(sys.argv[1])
    out_dir = Path(sys.argv[2])
    out_dir.mkdir(parents=True, exist_ok=True)
    contact_sheet(icon_dir, out_dir / "sheet.png")
    for name in variant_names(icon_dir):
        render(icon_dir / f"{name}.svg", 256).save(out_dir / f"{name}-256.png")
    update_preview(icon_dir)
    if len(sys.argv) > 3:
        ico_name = sys.argv[4] if len(sys.argv) > 4 else "exportrw.ico"
        build_ico(icon_dir, sys.argv[3], icon_dir / ico_name)
    print("ok")
