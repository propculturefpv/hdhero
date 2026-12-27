#!/usr/bin/env python3
"""Check the firmware package that was really built.

    check_package.py [out/HDZERO_GOGGLE2-*.bin]

Reads the jffs2 image inside the package, so it sees the modes and files the
goggles will see, and checks:
  - the closed binaries are the ones in the repository, byte for byte
  - every script and program can be executed, with no Windows line endings
  - every library a program needs is in the package or known to be in the base
    system, so SSH, curl and the recorder can start
  - nothing says the services were already installed
  - the updater in the package accepts the package
"""
import hashlib
import io
from pathlib import Path
import re
import struct
import sys
import tarfile
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
APP_LIMIT = 8 << 20
# Libraries that programs in the unmodified Ripples 1.2.3 package need and that it
# does not contain, so the root filesystem has to provide them.
BASE_SYSTEM = set((Path(__file__).parent / "base_system_libraries.txt").read_text().split())
problems = []


def check(ok, message):
    if not ok:
        problems.append(message)


def rtime(data, size):
    """The jffs2 "rtime" compressor: a byte, then how much to repeat from where
    that byte was last seen."""
    positions, out = [0] * 256, bytearray()
    for i in range(0, len(data) - 1, 2):
        value, repeat = data[i], data[i + 1]
        out.append(value)
        back = positions[value]
        positions[value] = len(out)
        for k in range(repeat):
            out.append(out[back + k])
        if len(out) >= size:
            break
    return bytes(out)


def read_jffs2(image):
    """{path: (mode, contents)} for a freshly made, little-endian image."""
    entries, inodes, at = {}, {}, 0
    while at + 12 <= len(image):
        magic, kind, length = struct.unpack_from("<HHI", image, at)
        if magic != 0x1985 or length < 12:
            at += 4
            continue
        if kind == 0xE001:  # name -> inode
            parent, version, number = struct.unpack_from("<III", image, at + 12)
            size = image[at + 28]
            entries[number] = (parent, image[at + 40:at + 40 + size].decode())
        elif kind == 0xE002:  # data
            number, version, mode = struct.unpack_from("<III", image, at + 12)
            offset, packed, size = struct.unpack_from("<III", image, at + 44)
            data = image[at + 68:at + 68 + packed]
            how = image[at + 56]
            if size and how == 6:
                data = zlib.decompress(data)
            elif size and how == 2:
                data = rtime(data, size)
            elif size and how == 1:
                data = bytes(size)
            elif size and how != 0:
                raise SystemExit("unknown jffs2 compression %d" % how)
            inodes.setdefault(number, []).append((version, mode, offset, data))
        at += (length + 3) & ~3

    files = {}
    for number, (parent, name) in entries.items():
        while parent != 1:
            parent, up = entries[parent]
            name = up + "/" + name
        contents, mode = bytearray(), 0
        for _, mode, offset, data in sorted(inodes.get(number, []), key=lambda n: n[0]):
            contents[offset:offset + len(data)] = data
        files[name] = (mode, bytes(contents))
    return files


def needed_libraries(elf):
    """DT_NEEDED names of a 32-bit little-endian ELF file."""
    table, = struct.unpack_from("<I", elf, 28)
    entry_size, count = struct.unpack_from("<HH", elf, 42)
    segments = [struct.unpack_from("<8I", elf, table + i * entry_size) for i in range(count)]
    dynamic = [s for s in segments if s[0] == 2]
    if not dynamic:
        return []
    tags = list(struct.iter_unpack("<II", elf[dynamic[0][1]:dynamic[0][1] + dynamic[0][4] // 8 * 8]))
    if not any(tag == 1 for tag, _ in tags):
        return []
    strings = next(value for tag, value in tags if tag == 5)
    base = next(s[1] + strings - s[2] for s in segments if s[0] == 1 and s[2] <= strings < s[2] + s[4])
    return [elf[base + v:elf.index(b"\0", base + v)].decode() for tag, v in tags if tag == 1]


def check_image(image):
    check(len(image) <= APP_LIMIT, "app.fex is larger than the app partition")
    files = read_jffs2(image)
    source = ROOT / "mkapp/app"
    for path in source.rglob("*"):
        # The image is made from a copy, so this also proves the copy is complete.
        # These are built, or picked for the platform.
        name = path.relative_to(source).as_posix()
        if path.is_file() and name not in ("version", "ko/vdpo.ko", "app/HDZGOGGLE", "app/record/record", "app/record/rtspLive"):
            check(files.get(name, (0, None))[1] == path.read_bytes(), "%s is missing or different" % name)
    for name in ("app/HDZGOGGLE", "app/record/record", "app/record/rtspLive", "version"):
        check(name in files, "%s is missing" % name)

    known = {path.relative_to(source).as_posix() for path in source.rglob("*")}
    libs = {path.name for path in (ROOT / "lib").rglob("*.so*")}
    for name in files:
        built = name in ("app/HDZGOGGLE", "app/record/record", "app/record/rtspLive", "version", "platform", "ko/vdpo.ko")
        check(built or name in known or Path(name).name in libs, "%s is not in the source" % name)

    libraries = {Path(name).name for name in files if ".so" in Path(name).name}
    programs = 0
    for name, (mode, data) in files.items():
        script = data[:2] == b"#!" or name.endswith(".sh")
        elf = data[:4] == b"\x7fELF" and not name.endswith(".ko")
        if script:
            check(b"\r\n" not in data, "%s has Windows line endings" % name)
        if script or (elf and data[16] == 2):
            programs += 1
            # These are only ever sourced.
            check(mode & 0o111 == 0o111, "%s is not executable (mode %o)" % (name, mode & 0o777))
        if elf:
            for library in needed_libraries(data):
                check(library in libraries | BASE_SYSTEM, "%s needs %s, which is not there" % (name, library))
    # The service scripts put these where the system looks for them.
    for script in (n for n in files if n.startswith("services/scripts/install/")):
        for target in re.findall(r"ln -\w+ /mnt/app/(\S+)", files[script][1].decode(errors="replace")):
            check(target in files, "%s links to %s, which is not there" % (script, target))
    check("services/scripts/install/install.done" not in files, "the services are marked as installed")
    check(programs > 40, "only %d programs found" % programs)
    return files


def check_updater(package, parts):
    """Install the package on fake chips with the update script it contains.
    check_image() has shown that this script is the one in the repository."""
    sys.path.insert(0, str(ROOT / "test/update"))
    import test_update
    with tempfile.TemporaryDirectory(prefix="hdz-package-") as tmp:
        goggle = test_update.update(Path(tmp) / "goggle", package.read_bytes(), name=package.name)
        rx, va = (next(d for n, d in parts.items() if kind in n) for kind in ("_RX-", "_VA-"))
        check(goggle.code == 0 and goggle.app_written, "the updater rejects this package:\n" + goggle.out)
        check(goggle.flash("mtd8", 0, len(rx)) == rx and goggle.flash("mtd9", 0, len(rx)) == rx,
              "the updater did not write RX")
        check(goggle.flash("mtd10", 0, len(va)) == va and goggle.flash("mtd10", 8 << 20, len(va)) == va,
              "the updater did not write both copies of VA")


def main():
    if len(sys.argv) > 1:
        packages = [Path(sys.argv[1])]
    else:
        packages = sorted((ROOT / "build_goggle2/out").glob("HDZERO_GOGGLE2-*.bin"))
    if len(packages) != 1:
        raise SystemExit("expected one package, found %s" % packages)
    package = packages[0]
    with tarfile.open(package) as outer:
        parts = {m.name: outer.extractfile(m).read() for m in outer.getmembers()}
    for kind in ("RX", "VA"):
        name = [n for n in parts if re.fullmatch(r"HDZGOGGLE_%s-\d+\.bin" % kind, n)]
        check(len(name) == 1, "expected one HDZGOGGLE_%s file" % kind)
        blob = ROOT / ("mkapp/hal/goggle2/HDZGOGGLE_%s.bin" % kind)
        check(name and parts[name[0]] == blob.read_bytes(), "%s differs from the repository" % kind)
    inner = [n for n in parts if re.fullmatch(r"hdzgoggle_app_ota-.*\.tar", n)]
    check(len(inner) == 1, "expected one hdzgoggle_app_ota file")
    with tarfile.open(fileobj=io.BytesIO(parts[inner[0]])) as app:
        image = app.extractfile("app.fex").read()
        md5 = app.extractfile("app.fex.md5").read().decode().strip()
    check(hashlib.md5(image).hexdigest() == md5, "app.fex does not match its MD5")
    files = check_image(image)
    check_updater(package, parts)
    for problem in problems:
        print("FAIL: " + problem)
    print("%s: %d files, %d problems" % (package.name, len(files), len(problems)))
    return bool(problems)


if __name__ == "__main__":
    sys.exit(main())
