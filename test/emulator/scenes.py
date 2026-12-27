#!/usr/bin/env python3
"""Screenshots of on-screen messages that no menu page shows.

    scenes.py <emulator binary> <output dir>

Run in the dev container, like walk_pages.py. Look at the pictures.
"""
import concurrent.futures
from pathlib import Path
import subprocess
import sys
import time

from walk_pages import Emulator


def display_sleep(emulator, shot):
    time.sleep(50)  # auto_off=0 dims after 60 s and warns 15 s before
    shot("warning")


def battery(emulator, shot):
    emulator.key("d", hold=0.7, pause=3)  # menu -> video
    shot("low")
    emulator.key("d", pause=0.6)
    shot("silenced")


def video(emulator, shot):
    """The left half is red and the right half is blue."""
    emulator.key("d", hold=0.7, pause=3)  # menu -> video
    path = shot("shown")
    for place, expected in (("480,540", "red"), ("1440,540", "blue")):
        color = subprocess.run(["convert", path, "-format", "%[fx:int(255*p{" + place + "}.r)] %[fx:int(255*p{" + place + "}.b)]", "info:"],
                               capture_output=True, text=True, check=True).stdout.split()
        red, blue = map(int, color)
        if not (red > 200 > 60 > blue if expected == "red" else blue > 200 > 60 > red):
            raise RuntimeError("no %s video at %s: %s" % (expected, place, color))


def is_logo(path):
    """Whether the lower stroke of the logo is there, in our amber."""
    color = subprocess.run(["convert", path, "-format", "%[pixel:p{960,722}]", "info:"], capture_output=True, text=True, check=True).stdout
    return "255,176,0" in color


def startup(emulator, shot):
    """The logo comes first and gives way to the menu."""
    if not is_logo(shot("logo")):
        raise RuntimeError("no logo")
    time.sleep(4)
    if is_logo(shot("menu")):
        raise RuntimeError("the logo stays")


def startup_video(emulator, shot):
    """The logo gives way to the video as soon as that is there."""
    time.sleep(1)
    if is_logo(shot("video")):
        raise RuntimeError("the logo covers the video")


def startup_key(emulator, shot):
    """The dial works at once."""
    emulator.key("w", pause=0.7)
    if is_logo(shot("menu")):
        raise RuntimeError("the logo stays")


SCENES = {
    "startup": (startup, "", 0),
    "startup-hdzero": (startup_video, "[autoscan]\nstatus=1\nsource=1\n", 0),
    "startup-av": (startup_video, "[autoscan]\nstatus=1\nsource=3\n", 0),
    "startup-hdmi": (startup_video, "[autoscan]\nstatus=1\nsource=4\n", 0),
    "startup-key": (startup_key, "", 0),
    "display-sleep": (display_sleep, "[image]\nauto_off=0\n"),
    "battery": (battery, "[power]\nwarning_type=2\nvoltage=4200\ncell_count_mode=1\ncell_count=6\n"),
    "video": (video, ""),
}


def run(index, name, binary, out):
    scene, settings, *wait = SCENES[name]
    emulator = Emulator(binary, settings, ":%d" % (200 + index), out / ("%s.log" % name), notice=False)

    def shot(label):
        path = out / ("%s-%s.png" % (name, label))
        emulator.shot(path)
        return path

    try:
        emulator.wait_for("Goggle emulator", 60)
        time.sleep(*wait or [4])  # until the logo is gone
        scene(emulator, shot)
        return None
    except Exception as error:  # report every scene, not only the first failure
        return str(error)
    finally:
        emulator.close()


if __name__ == "__main__":
    binary, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor() as pool:
        results = {n: pool.submit(run, i, n, binary, out) for i, n in enumerate(SCENES)}
    for name, result in results.items():
        print("%s: %s" % (name, result.result() or "PASS"))
    sys.exit(any(r.result() for r in results.values()))
