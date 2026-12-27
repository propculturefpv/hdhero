#!/usr/bin/env python3
"""Run the real firmware update scripts against fake flash chips.

The scripts are copied into a scratch directory with every device path in them
rewritten to point inside it, and the device tools (mtd_debug, insmod, i2cset,
...) are replaced by the stubs below. No real device is ever opened, and the
shipped scripts need no test hooks.

Each case injects one fault and checks what ended up in the fake flash, what
was erased, and what the script told the user interface.

    test_update.py [case ...]      run all cases, or only the named ones
    HDZ_TEST_SH="busybox ash"      shell to run the scripts with. The default is
                                   BusyBox, as on the goggles, else sh.
"""
import concurrent.futures
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "mkapp/app/script"
SHELL = shlex.split(os.environ.get("HDZ_TEST_SH") or
                    ("busybox ash" if shutil.which("busybox") else "sh"))

RX_SIZE = 1 << 20
VA_SIZE = 16 << 20
VA_SLOT = 8 << 20
APP_LIMIT = 8 << 20

# Absolute device paths in the scripts: /mnt/..., /tmp/..., /sys/..., /dev/mtd8.
DEVICE_PATH = re.compile(r"(?<![\w}./*])/(?:mnt|tmp|sys)/|(?<![\w}./*])/dev/mtd")

# One stub does the work of every device tool. It appends each call to a log
# and applies the faults listed in faults.json.
STUB = "#!" + sys.executable + " -IS" + r'''
import json, os, sys, time
base = os.environ["HDZ_TEST_ROOT"]
name = os.path.basename(sys.argv[0])
args = sys.argv[1:]
log = os.path.join(base, "calls.log")
with open(log, "a") as f:
    f.write(json.dumps([name] + args) + "\n")
faults = json.load(open(os.path.join(base, "faults.json")))

def fault(kind, *match):
    """True if an armed fault matches. "times" limits how often it fires."""
    for i, item in enumerate(faults):
        if item["kind"] != kind or any(item.get(k) not in (None, v) for k, v in match):
            continue
        counter = os.path.join(base, "fault-%d" % i)
        used = int(open(counter).read()) if os.path.exists(counter) else 0
        if used >= item.get("times", 1 << 30):
            continue
        open(counter, "w").write(str(used + 1))
        return True
    return False

if name in ("sleep", "usleep", "sync"):
    sys.exit(0)
if name in ("insmod", "rmmod"):
    if name == "insmod" and fault("insmod"):
        sys.exit(1)
    state = os.path.join(base, "module")
    if name == "insmod":
        open(state, "w").close()
    elif os.path.exists(state):
        os.unlink(state)
    sys.exit(0)
if name == "i2cset":
    sys.exit(1 if fault("i2cset") else 0)
if name == "hdz_upgrade_app.sh":
    if fault("app_source"):
        print("verify app.fex md5 fail")
        sys.exit(1)
    if fault("app_killed"):
        os.kill(os.getpid(), 9)
    open(os.path.join(base, "app-written"), "w").close()
    # The real script always fails its own read-back check. See the comment
    # in update_goggle2.sh.
    print("verify md5 fail")
    sys.exit(1)
if name != "mtd_debug":
    sys.exit("unexpected stub " + name)

action, dev = args[0], args[1]
dev = os.path.basename(dev)
path = os.path.join(base, "dev", dev)
if not os.path.exists(os.path.join(base, "module")):
    print("open()", file=sys.stderr)
    sys.exit(1)
if action == "info":
    if fault("info", ("dev", dev)):
        sys.exit(1)
    size = os.path.getsize(path)
    if fault("wrong_size", ("dev", dev)):
        size //= 2
    print("mtd.type = MTD_NORFLASH")
    print("mtd.size = %d (%dM)" % (size, size >> 20))
    print("mtd.erasesize = 65536 (64K)")
    sys.exit(0)
offset, length = int(args[2]), int(args[3])
where = (("dev", dev), ("offset", offset))
if action == "erase":
    if fault("erase", *where):
        print("MEMERASE: Input/output error", file=sys.stderr)
        sys.exit(1)
    with open(path, "r+b") as f:
        f.seek(offset)
        f.write(b"\xff" * length)
    print("Erased %d bytes from address 0x%08x in flash" % (length, offset))
elif action == "write":
    if fault("write", *where):
        print("write(): Input/output error", file=sys.stderr)
        sys.exit(1)
    data = open(args[4], "rb").read()[:length]
    if fault("short_write", *where):
        data = data[: len(data) // 2]
    with open(path, "r+b") as f:
        f.seek(offset)
        old = f.read(len(data))
        f.seek(offset)
        # NOR flash can only clear bits, so a write without an erase corrupts.
        f.write(bytes(a & b for a, b in zip(old, data)))
    if fault("flip", *where):
        with open(path, "r+b") as f:
            f.seek(offset + 100)
            byte = f.read(1)[0]
            f.seek(offset + 100)
            f.write(bytes([byte ^ 1]))
elif action == "read":
    if fault("read", *where):
        print("read(): Input/output error", file=sys.stderr)
        sys.exit(1)
    with open(path, "rb") as f:
        f.seek(offset)
        data = f.read(length)
    if fault("bad_read", *where):
        data = bytes([data[0] ^ 0x80]) + data[1:]
    open(args[4], "wb").write(data)
else:
    sys.exit("unexpected mtd_debug " + action)
'''

STUBS = ["mtd_debug", "insmod", "rmmod", "i2cset", "hdz_upgrade_app.sh",
         "sleep", "usleep", "sync"]


def blob(seed, size):
    """Deterministic bytes that look nothing like erased flash."""
    out = hashlib.shake_128(seed.encode()).digest(size)
    return out


RX = blob("rx", 7805)
VA = blob("va", 300000)
OLD_RX = blob("old-rx", 7805)
OLD_VA = blob("old-va", 300000)


def tar_bytes(members):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.GNU_FORMAT) as tar:
        for name, data in members:
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    return buffer.getvalue()


def package(platform="HDZGOGGLE2", app=None, md5=None, rx=RX, va=VA, drop=(), extra=()):
    if app is None:
        app = blob("app", 70000) + platform.encode() + blob("tail", 5000)
    if md5 is None:
        md5 = hashlib.md5(app).hexdigest()
    inner = [("app.fex", app), ("app.fex.md5", (md5 + "\n").encode())]
    inner = [m for m in inner if m[0] not in drop]
    stem = "HDZBOXPRO" if platform == "HDZBOXPRO" else "HDZGOGGLE"
    outer = [("hdzgoggle_app_ota-1.0.0.tar", tar_bytes(inner)),
             (stem + "_RX-77.bin", rx), (stem + "_VA-198.bin", va)]
    outer = [m for m in outer if not any(m[0].startswith(d) for d in drop)]
    return tar_bytes(outer + list(extra))


class Goggle:
    """A scratch directory that looks like the goggles to the scripts."""

    def __init__(self, base, platform="HDZGOGGLE2", faults=()):
        self.base = Path(base)
        self.platform = platform
        for d in ("dev", "bin", "tmp", "mnt/UDISK", "mnt/extsd", "mnt/app/ko"):
            (self.base / d).mkdir(parents=True)
        scripts = self.base / "mnt/app/script"
        shutil.copytree(SCRIPTS, scripts)
        for script in scripts.glob("*.sh"):
            text = DEVICE_PATH.sub(lambda m: str(self.base) + m.group(0), script.read_text())
            script.write_text(text)
        (self.base / "mnt/app/platform").write_text(platform)
        (self.base / "mnt/app/setting.ini").write_text("[settings]\nkept=1\n")
        for gpio in (131, 224, 228, 258):
            d = self.base / ("sys/class/gpio/gpio%d" % gpio)
            d.mkdir(parents=True)
            (d / "direction").write_text("out\n")
            (d / "value").write_text("9\n")
        (self.base / "faults.json").write_text(json.dumps(list(faults)))
        for name in STUBS:
            stub = self.base / "bin" / name
            stub.write_text(STUB)
            stub.chmod(0o755)
        for dev in ("mtd8", "mtd9"):
            self.seed(dev, RX_SIZE, [(0, OLD_RX)])
        slots = [(0, OLD_VA)]
        if platform == "HDZGOGGLE2":
            slots.append((VA_SLOT, OLD_VA))
        self.seed("mtd10", VA_SIZE, slots)

    def seed(self, dev, size, parts):
        data = bytearray(b"\xff" * size)
        for offset, content in parts:
            data[offset:offset + len(content)] = content
        (self.base / "dev" / dev).write_bytes(data)

    def flash(self, dev, offset, size):
        with open(self.base / "dev" / dev, "rb") as f:
            f.seek(offset)
            return f.read(size)

    def run(self, script, *args):
        env = dict(os.environ, HDZ_TEST_ROOT=str(self.base),
                   PATH="%s:%s" % (self.base / "bin", os.environ["PATH"]))
        result = subprocess.run(SHELL + [str(self.base / "mnt/app/script" / script), *args],
                                env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                text=True, errors="replace", timeout=120)
        self.out, self.code = result.stdout, result.returncode
        return result

    def calls(self, *prefix):
        log = self.base / "calls.log"
        if not log.exists():
            return []
        rows = [json.loads(line) for line in log.read_text().splitlines()]
        return [r for r in rows if r[:len(prefix)] == list(prefix)]

    def gpio(self, number):
        return (self.base / ("sys/class/gpio/gpio%d/value" % number)).read_text().strip()

    @property
    def app_written(self):
        return (self.base / "app-written").exists()


def update(base, data, faults=(), platform="HDZGOGGLE2", name="HDZERO_GOGGLE2-77-198-1.0.0.bin"):
    script = {"HDZGOGGLE2": "update_goggle2.sh", "HDZGOGGLE": "update_goggle.sh",
              "HDZBOXPRO": "update_boxpro.sh"}[platform]
    goggle = Goggle(base, platform, faults)
    path = goggle.base / "mnt/extsd" / name
    path.write_bytes(data)
    goggle.run(script, str(path))
    return goggle


def check(ok, message, goggle):
    if not ok:
        raise AssertionError("%s\n--- exit %s, output:\n%s" % (message, goggle.code, goggle.out))


def last_line(goggle):
    lines = [l for l in goggle.out.splitlines() if l.strip()]
    return lines[-1].strip() if lines else ""


def assert_success(g, va_slots=(0, VA_SLOT)):
    check(g.code == 0, "expected exit 0", g)
    check(last_line(g) == "all done", "last line must be 'all done'", g)
    for dev in ("mtd8", "mtd9"):
        check(g.flash(dev, 0, len(RX)) == RX, dev + " does not hold the new RX", g)
    for slot in va_slots:
        check(g.flash("mtd10", slot, len(VA)) == VA, "VA slot %d is wrong" % slot, g)
    check(g.app_written, "app partition was not written", g)
    check((g.base / "mnt/UDISK/setting.ini").read_text() == "[settings]\nkept=1\n",
          "settings were not saved", g)
    assert_released(g)


def assert_released(g):
    check(g.gpio(224) == "1" and g.gpio(228) == "0", "receivers left in reset", g)
    check(not (g.base / "module").exists(), "flash driver left loaded", g)


def assert_untouched(g):
    check(g.code == 1, "expected exit 1 (nothing changed)", g)
    check("all done" not in g.out, "claimed success", g)
    check(not g.calls("mtd_debug", "erase"), "erased flash after a failed validation", g)
    check(not g.calls("mtd_debug", "write"), "wrote flash after a failed validation", g)
    check(not g.calls("hdz_upgrade_app.sh"), "touched the app partition", g)
    for dev in ("mtd8", "mtd9"):
        check(g.flash(dev, 0, len(OLD_RX)) == OLD_RX, dev + " changed", g)


def assert_failed_midway(g):
    check(g.code == 2, "expected exit 2 (update incomplete)", g)
    check("all done" not in g.out, "claimed success", g)
    assert_released(g)


CASES = {}


def case(function):
    CASES[function.__name__] = function
    return function


# --- the update itself -----------------------------------------------------

@case
def good_package(d):
    assert_success(update(d, package()))


@case
def good_package_goggle1(d):
    assert_success(update(d, package("HDZGOGGLE"), platform="HDZGOGGLE",
                          name="HDZERO_GOGGLE-77-206-1.0.0.bin"), (0,))


@case
def good_package_boxpro(d):
    assert_success(update(d, package("HDZBOXPRO"), platform="HDZBOXPRO",
                          name="HDZERO_BOXPRO-77-211-1.0.0.bin"), (0,))


@case
def emergency_restore_without_argument(d):
    g = Goggle(d)
    (g.base / "mnt/extsd/HDZERO_GOGGLE2-77-198-1.0.0.bin").write_bytes(package())
    g.run("update_goggle2.sh")
    assert_success(g)


@case
def no_package_on_card(d):
    g = Goggle(d)
    g.run("update_goggle2.sh")
    check(last_line(g) == "skip", "expected skip", g)
    check(not g.calls("mtd_debug"), "touched flash", g)


@case
def two_packages_on_card(d):
    g = Goggle(d)
    for v in "12":
        (g.base / ("mnt/extsd/HDZERO_GOGGLE2-77-198-%s.bin" % v)).write_bytes(package())
    g.run("update_goggle2.sh")
    check(last_line(g) == "repeat", "expected repeat", g)
    check(not g.calls("mtd_debug"), "touched flash", g)


@case
def awkward_file_name(d):
    assert_success(update(d, package(), name="HDZERO_GOGGLE2-skip repeat $(x) 'q'.bin"))


@case
def matching_flash_is_not_erased(d):
    g = Goggle(d)
    g.seed("mtd8", RX_SIZE, [(0, RX)])
    g.seed("mtd9", RX_SIZE, [(0, RX)])
    g.seed("mtd10", VA_SIZE, [(0, VA), (VA_SLOT, VA)])
    path = g.base / "mnt/extsd/HDZERO_GOGGLE2-1.bin"
    path.write_bytes(package())
    g.run("update_goggle2.sh", str(path))
    assert_success(g)
    check(not g.calls("mtd_debug", "erase"), "erased flash that already matched", g)


@case
def one_good_va_copy_always_exists(d):
    """The second VA slot is finished and checked before the first is erased."""
    g = update(d, package())
    assert_success(g)
    ops = [(c[1], int(c[3])) for c in g.calls("mtd_debug")
           if c[2].endswith("mtd10") and c[1] in ("erase", "write")]
    check(ops == [("erase", VA_SLOT), ("write", VA_SLOT), ("erase", 0), ("write", 0)],
          "unexpected VA order %s" % ops, g)


# --- validation: nothing may be erased ------------------------------------

@case
def truncated_package(d):
    data = package()
    for i, cut in enumerate((0, 100, len(data) // 4, len(data) // 2, len(data) - 30000)):
        assert_untouched(update(Path(d) / str(i), data[:cut]))


@case
def truncated_inner_archive(d):
    inner = tar_bytes([("app.fex", blob("a", 9000) + b"HDZGOGGLE2")])[:4096]
    assert_untouched(update(d, tar_bytes([("hdzgoggle_app_ota-1.tar", inner),
                                          ("HDZGOGGLE_RX-77.bin", RX), ("HDZGOGGLE_VA-198.bin", VA)])))


@case
def not_an_archive(d):
    assert_untouched(update(d, blob("junk", 50000)))


@case
def missing_component(d):
    for i, part in enumerate(("hdzgoggle_app_ota", "HDZGOGGLE_RX", "HDZGOGGLE_VA",
                              "app.fex.md5", "app.fex")):
        drop = ("app.fex",) if part == "app.fex" else (part,)
        assert_untouched(update(Path(d) / str(i), package(drop=drop)))


@case
def empty_component(d):
    assert_untouched(update(Path(d) / "rx", package(rx=b"")))
    assert_untouched(update(Path(d) / "va", package(va=b"")))


@case
def duplicate_component(d):
    assert_untouched(update(d, package(extra=[("HDZGOGGLE_VA-184.bin", OLD_VA)])))


@case
def oversized_component(d):
    assert_untouched(update(Path(d) / "rx", package(rx=blob("r", RX_SIZE + 1))))
    # Fits the 16M chip but would run into the second copy on a Goggles 2.
    assert_untouched(update(Path(d) / "va", package(va=blob("v", VA_SLOT + 1))))
    big = b"HDZGOGGLE2" + blob("x", APP_LIMIT)
    assert_untouched(update(Path(d) / "app", package(app=big)))


@case
def app_md5_mismatch(d):
    assert_untouched(update(d, package(md5="0" * 32)))


@case
def wrong_platform_package(d):
    # A Goggles 1 package renamed for the Goggles 2: every file name matches.
    assert_untouched(update(Path(d) / "g1", package("HDZGOGGLE")))
    assert_untouched(update(Path(d) / "boxpro", package("HDZBOXPRO")))
    assert_untouched(update(Path(d) / "g2-on-g1", package(), platform="HDZGOGGLE",
                            name="HDZERO_GOGGLE-1.bin"))


@case
def manifest_mismatch(d):
    bad = "%s  HDZGOGGLE_RX-77.bin\n%s  HDZGOGGLE_VA-198.bin\n" % (
        hashlib.md5(RX).hexdigest(), "0" * 32)
    assert_untouched(update(d, package(extra=[("hdhero.md5", bad.encode())])))


@case
def manifest_match(d):
    good = "%s  HDZGOGGLE_RX-77.bin\n%s  HDZGOGGLE_VA-198.bin\n" % (
        hashlib.md5(RX).hexdigest(), hashlib.md5(VA).hexdigest())
    assert_success(update(d, package(extra=[("hdhero.md5", good.encode())])))


@case
def flash_chip_missing_or_wrong(d):
    n = 0
    for kind in ("info", "wrong_size"):
        for dev in ("mtd8", "mtd9", "mtd10"):
            n += 1
            assert_untouched(update(Path(d) / str(n), package(), [{"kind": kind, "dev": dev}]))


@case
def flash_unreadable(d):
    """If read-back cannot work, find out before erasing."""
    for dev in ("mtd8", "mtd9", "mtd10"):
        assert_untouched(update(Path(d) / dev, package(), [{"kind": "read", "dev": dev}]))


@case
def driver_does_not_load(d):
    assert_untouched(update(d, package(), [{"kind": "insmod"}]))


# --- faults after the first erase ------------------------------------------

REGIONS = [("mtd8", 0), ("mtd9", 0), ("mtd10", VA_SLOT), ("mtd10", 0)]


def persistent(d, kind):
    for i, (dev, offset) in enumerate(REGIONS):
        g = update(Path(d) / str(i), package(), [{"kind": kind, "dev": dev, "offset": offset}])
        assert_failed_midway(g)
        check(not g.app_written, "went on to the app after %s failed" % dev, g)
        tries = [c for c in g.calls("mtd_debug", "erase")
                 if c[2].endswith(dev) and int(c[3]) == offset]
        check(1 < len(tries) <= 5, "expected a few retries, saw %d" % len(tries), g)
        if (dev, offset) == ("mtd10", VA_SLOT):
            check(g.flash("mtd10", 0, len(OLD_VA)) == OLD_VA, "lost the only good VA copy", g)


@case
def erase_fails(d):
    persistent(d, "erase")


@case
def write_fails(d):
    persistent(d, "write")


@case
def short_write_reported_as_ok(d):
    persistent(d, "short_write")


@case
def corrupt_write(d):
    persistent(d, "flip")


@case
def transient_faults_are_retried(d):
    n = 0
    for kind in ("erase", "write", "short_write", "flip"):
        for dev, offset in REGIONS:
            n += 1
            assert_success(update(Path(d) / str(n), package(),
                                  [{"kind": kind, "dev": dev, "offset": offset, "times": 1}]))


@case
def bad_read_back(d):
    """A wrong read-back on every try is a failure, even if the write was good."""
    for i, (dev, offset) in enumerate(REGIONS):
        assert_failed_midway(update(Path(d) / str(i), package(),
                                    [{"kind": "bad_read", "dev": dev, "offset": offset}]))


@case
def app_partition_fails(d):
    g = update(Path(d) / "source", package(), [{"kind": "app_source"}])
    assert_failed_midway(g)
    g = update(Path(d) / "killed", package(), [{"kind": "app_killed"}])
    assert_failed_midway(g)


@case
def progress_reaches_100_only_on_success(d):
    g = update(Path(d) / "ok", package())
    check((g.base / "tmp/progress_goggle").read_text().strip() == "100", "expected 100", g)
    g = update(Path(d) / "bad", package(), [{"kind": "write"}])
    check((g.base / "tmp/progress_goggle").read_text().strip() != "100", "claimed 100", g)


@case
def scripts_for_every_goggle_are_identical(d):
    texts = {(SCRIPTS / n).read_bytes() for n in
             ("update_goggle.sh", "update_goggle2.sh", "update_boxpro.sh")}
    assert len(texts) == 1, "update scripts differ"


# --- write_flashes.sh: bare RX/VA files on the card at boot ----------------

def boot_flash(base, rx=None, va=None, faults=(), keep=False):
    g = Goggle(base, faults=faults)
    if rx is not None:
        (g.base / "mnt/extsd/HDZGOGGLE_RX.bin").write_bytes(rx)
    if va is not None:
        (g.base / "mnt/extsd/HDZGOGGLE_VA.bin").write_bytes(va)
    if keep:
        (g.base / "mnt/extsd/DONOTREMOVE.txt").write_text("")
    g.run("write_flashes.sh")
    return g


def on_card(g, name):
    return (g.base / "mnt/extsd" / name).exists()


@case
def boot_nothing_to_do(d):
    g = boot_flash(d)
    check(not g.calls("mtd_debug") and not g.calls("insmod"), "touched hardware", g)


@case
def boot_flash_both(d):
    g = boot_flash(d, RX, VA)
    check(g.flash("mtd8", 0, len(RX)) == RX and g.flash("mtd9", 0, len(RX)) == RX, "RX wrong", g)
    check(g.flash("mtd10", 0, len(VA)) == VA and g.flash("mtd10", VA_SLOT, len(VA)) == VA, "VA wrong", g)
    check(not on_card(g, "HDZGOGGLE_RX.bin") and not on_card(g, "HDZGOGGLE_VA.bin"), "files left", g)
    assert_released(g)


@case
def boot_flash_keeps_files_when_asked(d):
    g = boot_flash(d, RX, VA, keep=True)
    check(on_card(g, "HDZGOGGLE_RX.bin") and on_card(g, "HDZGOGGLE_VA.bin"), "files removed", g)


@case
def boot_flash_failure_keeps_the_file(d):
    """The file is the user's only way to try again."""
    g = boot_flash(Path(d) / "va", va=VA, faults=[{"kind": "write", "dev": "mtd10", "offset": 0}])
    check(on_card(g, "HDZGOGGLE_VA.bin"), "deleted the VA file after a failed write", g)
    g = boot_flash(Path(d) / "rx", rx=RX, faults=[{"kind": "write", "dev": "mtd9"}])
    check(on_card(g, "HDZGOGGLE_RX.bin"), "deleted the RX file after a failed write", g)


@case
def boot_flash_rejects_bad_files(d):
    for i, (rx, va) in enumerate(((b"", None), (None, b""), (blob("r", RX_SIZE + 1), None),
                                  (None, blob("v", VA_SLOT + 1)))):
        g = boot_flash(Path(d) / str(i), rx, va)
        check(not g.calls("mtd_debug", "erase"), "erased for a bad file", g)


def run_case(name):
    with tempfile.TemporaryDirectory(prefix="hdz-update-") as directory:
        try:
            CASES[name](Path(directory) / "goggle")
        except AssertionError as error:
            return name, str(error)
        except Exception as error:  # a crash in one case must not hide the rest
            return name, "%s: %s" % (type(error).__name__, error)
    return name, None


def main():
    names = sys.argv[1:] or list(CASES)
    failed = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=min(8, os.cpu_count() or 2)) as pool:
        for name, error in pool.map(run_case, names):
            print("%s: %s" % (name, "FAIL" if error else "PASS"))
            if error:
                failed += 1
                print("    " + error.replace("\n", "\n    ")[:3000])
    print("%d passed, %d failed" % (len(names) - failed, failed))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
