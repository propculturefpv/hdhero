#!/usr/bin/env python3
"""Draw the icons that the goggles put over the video.

    icons.py <output dir>

Makes the folder GOGGLE as the app wants it: 36 pixels for 720 lines, and 54 in
FHD for 1080 lines. The names and what each icon means are those of the app. On an
SD card, resource/OSD/GOGGLE goes before the icons of the firmware.

White is normal, amber means look at it, red means act. Shapes have cut corners,
like the logo. The digits and letters are drawn here too, so no font is needed.

Needs rsvg-convert (librsvg), and gifs.sh needs ImageMagick for the two that blink.
"""
from pathlib import Path
import math
import struct
import subprocess
import sys
import zlib

WHITE, AMBER, RED, UNLIT = "#ffffff", "#ffb000", "#ff3b30", "#4a4a4a"
# Not quite black, and never the gray that the video shows through.
DARK = "#0a0a0a"
SEE_THROUGH = (127, 127, 127)
UNITS = 36
OUTLINE = 1.7

# On a grid of 4 by 7.
LETTERS = {
    "0": "M1 0H3L4 1V6L3 7H1L0 6V1Z", "1": "M.7 1.3L2.2 0V7", "2": "M0 1.2L1 0H3L4 1V2.6L0 7H4",
    "3": "M0 0H4L2.2 2.8H3L4 3.8V6L3 7H1L0 6", "4": "M3 7V0L0 4.9H4.4", "5": "M4 0H.2V3H3L4 4V6L3 7H1L0 6",
    "6": "M4 .9L3 0H1L0 1V6L1 7H3L4 6V4L3 3H0", "7": "M0 0H4L1.4 7",
    "8": "M1 0H3L4 1V2.5L3 3.4L4 4.3V6L3 7H1L0 6V4.3L1 3.4L0 2.5V1ZM1 3.4H3",
    "V": "M0 0L2 7L4 0", "L": "M0 0V7H4", "Q": "M1 0H3L4 1V6L3 7H1L0 6V1ZM2.4 4.8L4.4 7.4", "T": "M0 0H4M2 0V7",
    "X": "M0 0L4 7M4 0L0 7", "R": "M0 7V0H3L4 1V2.8L3 3.8H0M2 3.8L4 7", "E": "M4 0H0V7H4M0 3.4H3.2",
    "C": "M4 1L3 0H1L0 1V6L1 7H3L4 6", "M": "M0 7V0L2 3.4L4 0V7", "S": "M4 1L3 0H1L0 1V2.4L1 3.4H3L4 4.4V6L3 7H1L0 6",
}


class Icon:
    """Shapes, each with a dark edge that is behind all of them."""

    def __init__(self):
        self.edges, self.shapes = [], []

    def add(self, path, fill="none", stroke="none", width=0.0, place="", edge=OUTLINE, scale=1.0):
        joins = 'stroke-linejoin="miter" stroke-miterlimit="3" stroke-linecap="square"'
        if edge:
            behind = DARK if fill != "none" else "none"
            self.edges.append('<path d="%s" transform="%s" fill="%s" stroke="%s" stroke-width="%.2f" %s/>'
                              % (path, place, behind, DARK, width + 2 * edge / scale, joins))
        self.shapes.append('<path d="%s" transform="%s" fill="%s" stroke="%s" stroke-width="%.2f" %s/>'
                           % (path, place, fill, stroke, width, joins))
        return self

    def text(self, text, x, y, height, color=WHITE, weight=1.35, edge=OUTLINE, gap=2.1):
        scale = height / 7
        for index, letter in enumerate(text):
            place = "translate(%.2f %.2f) scale(%.3f)" % (x + index * (4 + gap) * scale, y, scale)
            self.add(LETTERS[letter], stroke=color, width=weight, place=place, edge=edge, scale=scale)
        return self

    def svg(self):
        return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 %d %d">%s%s</svg>'
                % (UNITS, UNITS, "".join(self.edges), "".join(self.shapes)))


def octagon(x, y, radius):
    points = [(x + radius * math.cos(math.radians(a)), y + radius * math.sin(math.radians(a))) for a in range(22, 382, 45)]
    return "M" + "L".join("%.2f %.2f" % point for point in points) + "Z"


def fan(speed):
    icon = Icon()
    for angle in range(20, 380, 90):
        icon.add("M-1 -2.5L-.5 -11L6 -9.5L7.5 -5.5L2.5 -1Z", fill=WHITE, place="translate(13.2 14) rotate(%d)" % angle, edge=1.5)
    icon.add(octagon(13.2, 14, 2.2), fill=DARK, edge=0)
    return icon.text(str(speed), 24.4, 17, 14.5, weight=1.6)


def antenna(bars):
    icon = Icon()
    color = AMBER if bars == 1 else WHITE
    for index in range(5):
        x, top = 3 + index * 6.4, 25 - index * 5.2
        icon.add("M%.1f 32.5V%.1fL%.1f %.1fH%.1fV32.5Z" % (x, top + 1.8, x + 1.8, top, x + 4.5),
                 fill=color if index < bars else UNLIT, edge=1.4)
    if bars == 0:
        icon.add("M4 5L12 13M12 5L4 13", stroke=RED, width=2.8)
    return icon


def link(quality):
    color = RED if quality < 3 else AMBER if quality < 5 else WHITE
    icon = Icon().text("VLQ", 5.5, 3.5, 7.6, weight=1.5)
    icon.add("M3.4 23.4L7.6 19.4H13.4L17.6 23.4", stroke=WHITE, width=2.5)
    icon.add("M7 28L9 26H12L14 28", stroke=WHITE, width=2.3)
    icon.add(octagon(10.5, 32, 1.7), fill=WHITE)
    return icon.text(str(quality), 24.2, 18, 14.3, color, weight=1.6)


def goggles(icon, x, y, width, color=WHITE):
    """Those of the logo, as far as there is room."""
    scale = width / 20
    place = "translate(%.2f %.2f) scale(%.3f)" % (x, y, scale)
    icon.add("M2 0H8L10 1.2L12 0H18L20 2.5L19.4 7L16.5 10H13.3L11 7H9L6.7 10H3.5L.6 7L0 2.5Z", fill=color, place=place, scale=scale)
    icon.add("M2.8 2.4H8.4L7.6 5.8L5.9 7.7H4.2L2.6 5.6Z", fill=DARK, place=place, edge=0)
    return icon.add("M17.2 2.4H11.6L12.4 5.8L14.1 7.7H15.8L17.4 5.6Z", fill=DARK, place=place, edge=0)


def thermometer(level, most, label):
    """Empty at level 1, full at the last."""
    color = RED if level == most else AMBER if level >= most - 2 else WHITE
    icon = Icon()
    icon.add("M5.8 4L7.4 2.4H10.6L12.2 4V21.6L14.8 24.6V29.2L11.6 32.6H6.4L3.2 29.2V24.6L5.8 21.6Z",
             fill=DARK, stroke=WHITE if color == WHITE else color, width=1.9)
    icon.add(octagon(9, 26.9, 3.3), fill=color, edge=0)
    top = 23 - 16.5 * (level - 1) / (most - 1)
    icon.add("M7.7 26V%.2fH10.3V26Z" % top, fill=color, edge=0)
    if level == most:
        icon.add("M24.6 4.5H28.4L27.6 13H25.4Z", fill=RED).add(octagon(26.5, 17, 1.9), fill=RED)
    else:
        for tick in range(3):
            icon.add("M18 %.1fH%.1f" % (5.5 + tick * 5.5, 22 if tick % 2 else 24.5), stroke=WHITE, width=1.7, edge=1.4)
    if label == "VTX":
        return icon.text("VTX", 18.9, 25.6, 6.6, weight=1.35, gap=1.8)
    return goggles(icon, 17.4, 24, 16.6)


def lock():
    icon = Icon().add("M11 15V8L14.4 4.2H21.6L25 8V15", stroke=WHITE, width=3)
    icon.add("M5.4 14.5H30.6L33 17V31L30.6 33.4H5.4L3 31V17Z", fill=WHITE)
    return icon.text("3MS", 6.4, 19.5, 9.2, DARK, weight=1.5, edge=0, gap=2.4)


def no_card():
    icon = Icon().add("M12.4 3.4H29V32.6H7V9Z", fill=DARK, stroke=WHITE, width=2.2)
    for x in (13.4, 17.6, 21.8, 26):
        icon.add("M%.1f 7V11" % x, stroke=WHITE, width=1.5, edge=0)
    return icon.add("M13 16.8L23.4 27.2M23.4 16.8L13 27.2", stroke=RED, width=3.4, edge=0)


def recording():
    return Icon().add(octagon(18, 11.2, 7.6), fill=RED).text("REC", 6.6, 23.6, 9.4, weight=1.55, gap=2.3)


def low_battery(is_lit):
    icon = Icon().add("M31.4 8V14", stroke=RED, width=2.6)
    icon.add("M5.4 3.2H27L28.6 4.8V17.2L27 18.8H5.4L3.8 17.2V4.8Z", fill=RED if is_lit else DARK, stroke=RED, width=2.2)
    mark = WHITE if is_lit else RED
    icon.add("M14.4 5.2H18L17.3 11.8H15.1Z", fill=mark, edge=0).add(octagon(16.2, 15, 1.7), fill=mark, edge=0)
    return goggles(icon, 7.4, 23.2, 18.6)


def icons():
    yield from (("fan%d.bmp" % speed, fan(speed)) for speed in range(6))
    yield from (("ant%d.bmp" % (bars + 1), antenna(bars)) for bars in range(6))
    yield from (("VLQ%d.bmp" % (quality + 1), link(quality)) for quality in range(9))
    yield from (("VtxTemp%d.bmp" % level, thermometer(level, 8, "VTX")) for level in range(1, 9))
    yield from (("VrxTemp%d.bmp" % level, thermometer(level, 7, "goggles")) for level in range(1, 8))
    yield from (("llock.bmp", lock()), ("noSdcard.bmp", no_card()), ("recording.bmp", recording()))
    # The frames of the two that blink.
    yield from (("lowBattery-1.bmp", low_battery(True)), ("lowBattery-2.bmp", low_battery(False)))
    yield from (("VrxTemp7-1.bmp", thermometer(7, 7, "goggles")), ("VrxTemp7-2.bmp", thermometer(5, 7, "goggles")))


def pixels(svg, size):
    """Red, green, blue and alpha of each pixel."""
    png = subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size)], input=svg.encode(), capture_output=True, check=True).stdout
    data, at = b"", 8
    while at < len(png):
        length, kind = struct.unpack(">I4s", png[at:at + 8])
        if kind == b"IHDR":
            assert struct.unpack(">IIBB", png[at + 8:at + 18]) == (size, size, 8, 6), "not a picture with alpha"
        if kind == b"IDAT":
            data += png[at + 8:at + 8 + length]
        at += length + 12
    data, stride, before, rows = zlib.decompress(data), size * 4, bytes(size * 4), []
    for y in range(size):
        kind, line = data[y * (stride + 1)], bytearray(data[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            left, corner = (line[x - 4], before[x - 4]) if x >= 4 else (0, 0)
            above = before[x]
            guess = left + above - corner
            paeth = min((left, above, corner), key=lambda value: abs(guess - value))
            line[x] = (line[x] + (0, left, above, (left + above) // 2, paeth)[kind]) & 255
        before = bytes(line)
        rows.append([tuple(line[x:x + 4]) for x in range(0, stride, 4)])
    return rows


def finish(pixel):
    """There is no half transparent: either the video, or a color that is not its gray."""
    *color, alpha = pixel
    if alpha < 128:
        return SEE_THROUGH
    if all(abs(part - 127) <= 8 for part in color):
        return (140, 140, 140)
    return tuple(color)


def bitmap(rows):
    size = len(rows)
    padding = bytes(-size * 3 % 4)
    data = b"".join(b"".join(bytes(reversed(pixel)) for pixel in row) + padding for row in reversed(rows))
    return struct.pack("<2sIHHIIiiHHIIiiII", b"BM", 54 + len(data), 0, 0, 54, 40, size, size, 1, 24, 0, len(data), 2835, 2835, 0, 0) + data


if __name__ == "__main__":
    out = Path(sys.argv[1]) / "GOGGLE"
    (out / "FHD").mkdir(parents=True, exist_ok=True)
    for name, icon in icons():
        for folder, size in ((out, 36), (out / "FHD", 54)):
            (folder / name).write_bytes(bitmap([[finish(pixel) for pixel in row] for row in pixels(icon.svg(), size)]))
