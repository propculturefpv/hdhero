#!/usr/bin/env python3
"""Make the fonts of the menu, src/fonts/menu_*.c, with the characters it needs.

LVGL's own fonts end at 48 pixels and have more than a thousand characters each,
and there is little room on the goggles. So each size here has only

- ASCII, for whatever a pilot types or a file is called,
- the Latin and Cyrillic letters of the translations,
- Chinese and Japanese characters in one size for the rows, `menu_cjk`, and in a
  larger one for the headings, `menu_cjk_title`. LVGL looks there for what the
  other fonts do not have.

Run it after a change of a translation or of the name of a page:

    docker run --rm -v "$PWD:/src" -w /src/utilities/font node:22 \\
        sh -c 'npm install --silent --global lv_font_conv@1.5.3 && python3 menu_fonts.py'

`menu_fonts.py --check` only tells whether a character is missing.
"""
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
LANGUAGES = sorted((ROOT / "mkapp/app/language").glob("*.ini"))
OUT = ROOT / "src/fonts"
MEDIUM, BOLD = "Montserrat-Medium.ttf", "Montserrat-Bold.ttf"
SIMPLIFIED, JAPANESE = "simhei.ttf", "NotoSansCJKjp-Regular.otf"

# Name, font, size, and the size on the BoxPro, whose display is two thirds.
FONTS = [
    ("small", MEDIUM, 28, 19),
    ("small_bold", BOLD, 28, 19),
    ("row", MEDIUM, 34, 23),
    ("row_bold", BOLD, 34, 23),
    ("list", MEDIUM, 42, 28),
    ("list_bold", BOLD, 42, 28),
    ("heading", BOLD, 60, 40),
    ("title", BOLD, 76, 51),
]
CJK = (34, 23)
CJK_TITLE = (60, 40)
# Symbols of FontAwesome that LVGL's keyboard uses: left, right and backspace.
SYMBOLS = "0xf053,0xf054,0xf55a"
# Also in large letters: what the questions and the updates say.
HEADINGS = ["Update", "Goggle", "Firmware", "Format SD Card", "Repair SD Card", "Clear DVR Folder", "Reset all settings",
            "Set Clock", "Apply Settings", "DO NOT POWER OFF", "WAIT", "Flashing", "FAILED", "SUCCESS", "Update complete",
            "Settings reset", "Delete", "Status", "Analog", "Auto", "Expansion", "SD Card Format Status",
            "SD Card Repair Status", "Formatting", "Repairing", "Menu", "not found", "Delete recording"]


def translations(path):
    found = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        match = re.match(r'\s*(.*?)\s*=\s*"(.*)"\s*$', line)
        if match:
            found.setdefault(match[1], match[2])
    return found


def is_cjk(character):
    return ord(character) >= 0x2e80


def page_names():
    pages = (ROOT / "rust/app/src/ui").glob("*.rs")
    return [name for page in pages for name in re.findall(r'Page::new\("([^"]+)"', page.read_text(encoding="utf-8"))]


def characters():
    """The letters of all fonts, and for each language those of rows and headings."""
    letters, rows, titles = set(map(chr, range(32, 127))) | set("°•"), {}, {}
    for path in LANGUAGES:
        texts = translations(path)
        everything = set("".join(texts.values()))
        letters |= {c for c in everything if not is_cjk(c)}
        rows[path.stem] = {c for c in everything if is_cjk(c)}
        large = "".join(texts.get(name, "") for name in HEADINGS + page_names())
        titles[path.stem] = {c for c in large if is_cjk(c)}
    # Whole alphabets, as a network or a file can have any name.
    letters |= set(map(chr, range(0x410, 0x450))) | set("Ёё")
    return letters, rows, titles


def codes(some):
    return ",".join(str(ord(c)) for c in sorted(some))


def convert(name, size, fonts, fallback=None, bpp=4):
    command = ["lv_font_conv", "--bpp", str(bpp), "--size", str(size), "--no-compress", "--format", "lvgl",
               "--lv-include", "lvgl/lvgl.h", "-o", "%s/menu_%s.c" % (OUT, name)]
    for font, wanted in fonts:
        if wanted:
            command += ["--font", font, "--range", wanted]
    if fallback:
        command += ["--lv-fallback", "menu_" + fallback]
    subprocess.run(command, cwd=HERE, check=True)


def cjk(name, size, wanted):
    japanese = wanted["ja_jp"] - wanted["zh_hans"]
    convert(name, size, [(SIMPLIFIED, codes(wanted["zh_hans"])), (JAPANESE, codes(japanese))])


def check():
    """Every character of a translation is in the fonts that show it."""
    letters, rows, titles = characters()
    failed = False
    for name, wanted in [("row_34", letters), ("cjk_34", set().union(*rows.values())), ("cjk_title_60", set().union(*titles.values()))]:
        ranges = re.search(r"Opts:(.*)", (OUT / ("menu_%s.c" % name)).read_text(encoding="utf-8"))[1]
        there = {chr(int(code, 0)) for part in re.findall(r"--range (\S+)", ranges) for code in part.split(",")}
        missing = "".join(sorted(wanted - there))
        if missing:
            print("menu_%s misses %s: run utilities/font/menu_fonts.py" % (name, missing))
            failed = True
    return failed


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        sys.exit(check())
    letters, rows, titles = characters()
    for scale in (0, 1):
        sizes = [size[scale] for size in (CJK, CJK_TITLE)]
        cjk("cjk_%d" % sizes[0], sizes[0], rows)
        cjk("cjk_title_%d" % sizes[1], sizes[1], titles)
        for name, font, *size in FONTS:
            large = name in ("heading", "title")
            fonts = [(font, codes(letters))]
            if name == "row":
                fonts.append(("FontAwesome5-Solid+Brands+Regular.woff", SYMBOLS))
            fallback = "cjk_title_%d" % sizes[1] if large else "cjk_%d" % sizes[0]
            convert("%s_%d" % (name, size[scale]), size[scale], fonts, fallback)
