#!/usr/bin/env python3
"""chkfixsd.sh must never repair a card that is still mounted."""
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SHELL = ["busybox", "ash"] if shutil.which("busybox") else ["bash"]


def repair(failed_umounts):
    """Returns (fsck ran, fsck.result, card mounted at the end)."""
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        (d / "mounts").write_text("/dev/mmcblk0p1 /mnt/extsd vfat rw 0 0\n")
        (d / "left").write_text(f"{failed_umounts}\n")
        fakes = {
            "umount": f'n=$(cat {d}/left); [ "$n" -gt 0 ] && echo $((n - 1)) > {d}/left && exit 1; : > {d}/mounts',
            "mount": f'echo "$1 $2 vfat rw 0 0" > {d}/mounts',
            "fsck.fat": f"[ -s {d}/mounts ] && touch {d}/damaged; touch {d}/ran; exit 1",
            "pidof": "exit 1", "sleep": ":", "gogglecmd": ":", "sdstat": ":", "run_record.sh": ":",
        }
        for name, body in fakes.items():
            (d / name).write_text(f"#!/bin/sh\n{body}\n")
            (d / name).chmod(0o755)
        (d / "record-env.sh").write_text("")
        text = (ROOT / "mkapp/app/script/chkfixsd.sh").read_text()
        for old, new in (("/mnt/app/app/record/", f"{d}/"), ("/mnt/app/script/", f"{d}/"), ("/bin/fsck.fat", f"{d}/fsck.fat"),
                         ("/tmp/fsck", f"{d}/fsck"), ("/proc/mounts", f"{d}/mounts")):
            text = text.replace(old, new)
        # Shell functions, because BusyBox prefers its own applets to PATH.
        text = "".join(f'{n}() {{ {d}/{n} "$@"; }}\n' for n in ("umount", "mount", "pidof", "sleep")) + text
        (d / "run.sh").write_text(text)
        subprocess.run([*SHELL, str(d / "run.sh")], capture_output=True, timeout=20)
        assert not (d / "damaged").exists(), "fsck ran on a mounted card"
        return (d / "ran").exists(), (d / "fsck.result").read_text().strip(), bool((d / "mounts").read_text())


assert repair(0) == (True, "1", True), "normal repair"
assert repair(2) == (True, "1", True), "the card is free after a while"
assert repair(99) == (False, "8", True), "the card stays in use"
print("card repair: normal, late and never-free card passed")
