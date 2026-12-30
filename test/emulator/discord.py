#!/usr/bin/env python3
"""Screenshots of the finished menu for people, with believable test data.

    discord.py <emulator binary> <output dir>

Run in the dev container with a card, `--tmpfs /mnt/extsd:size=64g`. The battery
and the signals come from rust/app/src/emulator/world.rs, which is not in the
firmware. The clips, their names and the sky are made here. Look at every picture.
"""
import concurrent.futures
from pathlib import Path
import subprocess
import sys
import time

from walk_pages import Emulator, page_names

CARD = Path("/mnt/extsd")
CLIPS = CARD / "DCIM/100HDZRO"
WORK = Path("/tmp/discord")
# Far enough from other channels that few of them hear it too.
SCAN = "5658h92,5453a71,5547h34,5880a52"
WORLD = {"HDZ_BATTERY_MV": "7920", "HDZ_SIGNALS": "5658h92,5740a71,5880h34,5806a52"}


def run(*command):
    subprocess.run([str(part) for part in command], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def landscape(path, seed, sky, haze, ground, horizon=700, clouds="45%,95%"):
    """A sky with soft clouds over a plain ground, 1928x1088 as the display wants it."""
    run("convert", "-size", "1928x%d" % horizon, "gradient:%s-%s" % (sky, haze),
        "(", "-size", "482x%d" % (horizon // 4), "-seed", seed, "plasma:white-black", "-colorspace", "Gray", "-blur", "0x9",
        "-level", clouds, "-resize", "1928x%d!" % horizon, ")",
        "-compose", "Screen", "-composite", WORK / "sky.png")
    run("convert", "-size", "1928x%d" % (1088 - horizon), "gradient:%s-%s" % (haze, ground), WORK / "ground.png")
    run("convert", WORK / "sky.png", WORK / "ground.png", "-append", "-blur", "0x2", path)


def make_card():
    """Six recordings that are only as large as real ones, and their previews."""
    WORK.mkdir(parents=True, exist_ok=True)
    CLIPS.mkdir(parents=True)
    looks = [("#2f6fb5", "#cfe0ee", "#3d5c2c"), ("#4a78a8", "#f0d6b4", "#4d4a2a"), ("#1f5aa0", "#bcd6ea", "#2f5a34"),
             ("#5b86b0", "#e6e9ea", "#5a6b3a"), ("#3a5f96", "#f2c79a", "#3b3a2c"), ("#2b7fc4", "#d8e8f2", "#46703a")]
    for number, look in enumerate(looks, 1):
        name = "hdz_%03d" % number
        landscape(WORK / "clip.png", number, *look, horizon=560 + 40 * (number % 4))
        # The app copies them here itself, but not in the emulator.
        run("convert", WORK / "clip.png", "-resize", "320x180!", "-sampling-factor", "1x1", "-quality", "92", "/tmp/%s.jpg" % name)
        with open(CLIPS / (name + ".ts"), "wb") as recording:
            recording.truncate(400 << 20)
    for number in (2, 6):
        (CLIPS / ("hdz_%03d.ts.star.txt" % number)).write_text("1\n")
    landscape(WORK / "flight.png", 11, "#1d5592", "#a9c8dc", "#35552a", horizon=640, clouds="50%,230%")
    run("ffmpeg", "-y", "-loop", "1", "-i", WORK / "flight.png", "-t", "1", "-r", "30", "-c:v", "mpeg1video", "-b:v", "12M",
        "-pix_fmt", "yuv420p", "-an", "-f", "mpeg", WORK / "sky.mpg")


class World(Emulator):
    def __init__(self, binary, settings, display, log_path):
        world = dict(WORLD, HDZ_EXTSD_ROOT=str(CARD), HDZ_MEDIA_DIR=str(CLIPS), HDZ_VIDEO=str(WORK / "sky.mpg"))
        if log_path.stem == "scan":
            world["HDZ_SIGNALS"] = SCAN
        super().__init__(binary, settings, display, log_path, notice=False, world=world)

    def go_to(self, page):
        for _ in range(page_names().index(page)):
            self.move_down()

    def turn(self, steps):
        for _ in range(steps):
            self.key("s")


def startup(emulator, shot):
    shot("1-startup")


def menu(emulator, shot):
    emulator.go_to("record")
    time.sleep(0.5)
    shot("2-menu")
    emulator.key("d", pause=1)
    shot("6-record-option")


def source(emulator, shot):
    emulator.go_to("source")
    emulator.key("d", pause=1)
    emulator.turn(2)
    shot("4-source")


def scan(emulator, shot):
    emulator.key("d", pause=1)
    emulator.key("d")
    emulator.wait_for("the scan found", 120)
    time.sleep(1.5)
    shot("5-scan-now")


def spectrum(emulator, shot):
    emulator.go_to("spectrum")
    emulator.key("d", pause=1)
    for number, name in enumerate(("a", "b", "c")):
        if number:
            emulator.key("d")
        time.sleep(22)  # for some sweeps
        shot("3%s-spectrum" % name)


def playback(emulator, shot):
    emulator.go_to("playback")
    emulator.key("d", pause=2)
    emulator.turn(1)
    shot("7-playback")


def flight(emulator, shot):
    time.sleep(8)
    shot("8-flight")


# Seconds until the app has found the card.
CHECKED = 8
SCENES = {"startup": (startup, "", 0), "menu": (menu, "", CHECKED), "source": (source, "", CHECKED), "scan": (scan, "", CHECKED),
          "spectrum": (spectrum, "", CHECKED), "playback": (playback, "", CHECKED),
          "flight": (flight, "[autoscan]\nstatus=1\nsource=1\n", CHECKED)}


def play(index, name, binary, out):
    scene, settings, wait = SCENES[name]
    emulator = World(binary, settings, ":%d" % (300 + index), WORK / (name + ".log"))
    try:
        emulator.wait_for("Goggle emulator", 60)
        time.sleep(wait)
        scene(emulator, lambda label: emulator.shot(out / (label + ".png")))
        return "PASS"
    except Exception as error:
        return "FAIL " + str(error)
    finally:
        emulator.close()


if __name__ == "__main__":
    binary, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    make_card()
    with concurrent.futures.ThreadPoolExecutor() as pool:
        results = {name: pool.submit(play, i, name, binary, out) for i, name in enumerate(SCENES)}
    for name, result in results.items():
        print("%s: %s" % (name, result.result()))
    sys.exit(any(result.result() != "PASS" for result in results.values()))
