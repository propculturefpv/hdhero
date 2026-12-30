#!/usr/bin/env python3
"""Open every menu page in the emulator, headless, and fail if one crashes.

Needs Xvfb, xdotool and ImageMagick, so run it inside the dev container:

    walk_pages.py <emulator binary> <output dir> [--settings FILE] [--only PAGE]

Every page gets a fresh emulator, so one page cannot leave the next in the
wrong place. The page is highlighted, entered, scrolled and left again. One
screenshot per page goes to the output dir, plus contact.png with all of them.
Look at contact.png: this script can tell that the menu was on the right entry
and that nothing crashed, not that the page looks right.

Each emulator runs in a scratch directory and never touches a real
setting.ini. With no --settings it starts with factory defaults.
"""
import argparse
import concurrent.futures
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
SANITIZER = re.compile(r"ERROR: AddressSanitizer|runtime error:|SUMMARY: \w+Sanitizer")
# Entering these turns the panel off or starts a scan, so only highlight them.
HIGHLIGHT_ONLY = {"sleep"}


def page_names():
    """In the order of the menu, and taken from there so new pages are included."""
    source = (ROOT / "rust/app/src/ui/menu.rs").read_text()
    body = source[source.index("\nfn pages()"):]
    return re.findall(r"&(\w+)::PAGE", body[:body.index("\n}\n")])


class Emulator:
    def __init__(self, binary, settings, display, log_path, notice, world=None, prepare=None):
        self.work = Path(tempfile.mkdtemp(prefix="hdz-emu-"))
        media = self.work / "sd/DCIM/100HDZRO"
        media.mkdir(parents=True)
        # The Playback page leaves at once when there is nothing to play, and it
        # hides files under 5 MB.
        shutil.copy(ROOT / "test/emulator/red-blue.mpg", self.work / "sd/loop.mpg")
        with open(media / "hdz_001.ts", "wb") as recording:
            recording.truncate(6 << 20)
        if prepare:
            prepare(self.work / "sd")
        # Boot to the menu, if not told otherwise. The default is to boot into a channel scan.
        if "[autoscan]" not in settings:
            settings += "\n[autoscan]\nstatus=2\n"
        if "file_version" not in settings:  # The app resets a file without it.
            settings = "[settings]\nfile_version=1\n" + settings
        (self.work / "setting.ini").write_text(settings + "\n" +
                                               ("" if notice else "[notice]\nunofficial_seen=true\n"))
        self.env = dict(os.environ, DISPLAY=display, HDZ_APP_ROOT=str(ROOT / "mkapp/app"),
                        HDZ_EXTSD_ROOT=str(self.work / "sd"), HDZ_MEDIA_DIR=str(media),
                        HDZ_VIDEO=str(self.work / "sd/loop.mpg"),
                        ASAN_OPTIONS="detect_leaks=0:abort_on_error=1",
                        UBSAN_OPTIONS="print_stacktrace=1") | (world or {})
        self.log_path = log_path
        self.log = open(log_path, "wb")
        self.xvfb = subprocess.Popen(["Xvfb", display, "-screen", "0", "1920x1080x24"],
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(1)
        self.app = subprocess.Popen([str(binary)], cwd=self.work, env=self.env,
                                    stdout=self.log, stderr=subprocess.STDOUT)

    def text(self):
        return self.log_path.read_text(errors="replace")

    def check(self):
        if self.app.poll() is not None:
            raise RuntimeError("emulator exited with %s\n%s" % (self.app.returncode, self.text()[-3000:]))
        if SANITIZER.search(self.text()):
            raise RuntimeError("sanitizer report in %s" % self.log_path)

    def wait_for(self, text, seconds):
        for _ in range(seconds * 5):
            self.check()
            if text in self.text():
                return
            time.sleep(0.2)
        raise RuntimeError("timed out waiting for %r" % text)

    def key(self, name, hold=0.08, pause=0.25):
        subprocess.run(["xdotool", "keydown", name], env=self.env, check=True)
        time.sleep(hold)
        subprocess.run(["xdotool", "keyup", name], env=self.env, check=True)
        time.sleep(pause)
        self.check()

    def moves(self):
        return len(re.findall(r"menu_nav: key", self.text()))

    def move_down(self):
        """Turn the wheel one notch and wait until the menu has moved."""
        before = self.moves()
        for _ in range(4):
            self.key("s", hold=0.1, pause=0.1)
            for _ in range(15):
                if self.moves() > before:
                    return
                time.sleep(0.1)
        raise RuntimeError("the menu does not follow the wheel")

    def shot(self, path):
        subprocess.run(["import", "-window", "root", str(path)], env=self.env, check=True)

    def close(self):
        for process in (self.app, self.xvfb):
            if process.poll() is None:
                process.kill()
            process.wait()
        self.log.close()
        shutil.rmtree(self.work, ignore_errors=True)


def visit(index, name, args, settings):
    label = "%02d-%s" % (index + 1, name)
    emulator = Emulator(args.binary.resolve(), settings, ":%d" % (100 + index),
                        args.out / (label + ".log"), notice=index == 0)
    try:
        emulator.wait_for("Goggle emulator", 60)
        time.sleep(4)  # until the logo is gone
        if index == 0:
            emulator.shot(args.out / "00-startup-notice.png")
            emulator.key("d", hold=0.7, pause=0.6)  # close it
        for _ in range(index):
            emulator.move_down()
        if emulator.moves() != index:
            raise RuntimeError("menu moved %d times, expected %d" % (emulator.moves(), index))
        if name not in HIGHLIGHT_ONLY:
            emulator.key("d", pause=0.8)
            for _ in range(2):
                emulator.key("s")
        time.sleep(0.4)
        emulator.shot(args.out / (label + ".png"))
        emulator.key("d", hold=0.7, pause=0.8)
        return label, None
    except (RuntimeError, subprocess.CalledProcessError) as error:
        return label, str(error)
    finally:
        emulator.close()


def start_with_video(args):
    """The goggles can go straight to the last source, which keeps the main thread
    busy until the video is there. The logo has to be whole before that. Reading the
    fonts takes 650 ms on the goggles, so here too: the first one is a pipe."""
    label = "start-with-video"

    def slow_font(card):
        # As `build.sh dist` does it: the parts that move are only on the card.
        pictures = card / "resource/OSD/GOGGLE"
        shutil.copytree(ROOT / "mkapp/app/resource/OSD/GOGGLE", pictures)
        shutil.copytree(ROOT / "utilities/splash/parts", pictures, dirs_exist_ok=True)
        pipe = card / "resource/OSD/FC/BTFL_000.bmp"
        pipe.parent.mkdir(parents=True)
        os.mkfifo(pipe)

        def feed():
            with open(pipe, "wb"):
                time.sleep(0.65)
        threading.Thread(target=feed, daemon=True).start()

    emulator = Emulator(args.binary.resolve(), "[autoscan]\nstatus=1\nsource=1\n", ":99",
                        args.out / (label + ".log"), notice=False, prepare=slow_font)
    try:
        emulator.wait_for("HDZero: open", 60)
        before = emulator.text().split("HDZero: open")[0]
        logo = re.search(r"startup screen: (\d+) pictures", before)
        if not logo or int(logo[1]) < 5:
            raise RuntimeError("the logo did not move, or was not whole before the video")
        return label, None
    except RuntimeError as error:
        return label, str(error)
    finally:
        emulator.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--settings", type=Path)
    parser.add_argument("--only")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    settings = args.settings.read_text(errors="replace") if args.settings else ""
    settings = re.sub(r"(?ms)^\[autoscan\].*?(?=^\[|\Z)", "", settings)  # Always to the menu.
    names = page_names()
    jobs = [(i, n) for i, n in enumerate(names) if args.only in (None, n)]
    failed = 0
    if not args.only:
        label, error = start_with_video(args)
        print("%s: %s" % (label, "FAIL " + error if error else "PASS"), flush=True)
        failed += bool(error)
    with concurrent.futures.ThreadPoolExecutor(max_workers=10) as pool:
        for label, error in pool.map(lambda job: visit(*job, args, settings), jobs):
            print("%s: %s" % (label, "FAIL " + error if error else "PASS"), flush=True)
            failed += bool(error)
    shots = sorted(str(p) for p in args.out.glob("[0-9][0-9]-*.png"))
    subprocess.run(["montage", *shots, "-tile", "4x", "-geometry", "640x360+4+4",
                    str(args.out / "contact.png")], check=True)
    print("%d pages, %d failed" % (len(jobs), failed))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
