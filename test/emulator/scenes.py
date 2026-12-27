#!/usr/bin/env python3
"""Screenshots of on-screen messages that no menu page shows.

    scenes.py <emulator binary> <output dir>

Run in the dev container, like walk_pages.py. Look at the pictures.
"""
import concurrent.futures
from pathlib import Path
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


SCENES = {
    "display-sleep": (display_sleep, "[image]\nauto_off=0\n"),
    "battery": (battery, "[power]\nwarning_type=2\nvoltage=4200\ncell_count_mode=1\ncell_count=6\n"),
}


def run(index, name, binary, out):
    scene, settings = SCENES[name]
    emulator = Emulator(binary, settings, ":%d" % (200 + index), out / ("%s.log" % name), notice=False)
    try:
        emulator.wait_for("Goggle emulator", 60)
        time.sleep(2)
        scene(emulator, lambda label: emulator.shot(out / ("%s-%s.png" % (name, label))))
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
