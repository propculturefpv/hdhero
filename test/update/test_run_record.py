#!/usr/bin/env python3
"""run_record.sh: repair crashes, respect a request to quit, and give up in the end."""
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SHELL = ["busybox", "ash"] if shutil.which("busybox") else ["sh"]


def run(statuses, uptimes=None):
    """Run with a recorder that ends with each status in turn. Returns (starts, status)."""
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        (d / "todo").write_text("\n".join(map(str, statuses)) + "\n")
        (d / "times").write_text("\n".join(map(str, uptimes or range(1000))) + "\n")
        (d / "uptime").write_text("0.00 0.00\n")
        (d / "record").write_text(f"""#!/bin/sh
echo start >> {d}/starts
status=$(head -n 1 {d}/todo); sed '1d' {d}/todo > {d}/t; mv {d}/t {d}/todo
time=$(head -n 1 {d}/times); sed '1d' {d}/times > {d}/t; mv {d}/t {d}/times
echo "$time.50 1.00" > {d}/uptime
[ "$status" -lt 128 ] || kill -$((status - 128)) $$
exit $status
""")
        (d / "record").chmod(0o755)
        text = (ROOT / "mkapp/app/script/run_record.sh").read_text()
        assert text.count("/mnt/app/app/record/record") == 1 and text.count("/proc/uptime") == 2
        text = text.replace("/mnt/app/app/record/record", f"{d}/record").replace("/proc/uptime", f"{d}/uptime")
        (d / "run.sh").write_text(text.replace("sleep 1", ":"))
        result = subprocess.run([*SHELL, str(d / "run.sh")], capture_output=True, timeout=20)
        return len((d / "starts").read_text().split()), result.returncode


assert run([0]) == (1, 0), "asked to quit"
assert run([1]) == (1, 1), "already running"
assert run([127]) == (1, 127), "cannot start, for example during an update"
assert run([134, 137, 0]) == (3, 0), "two crashes, then quit"
assert run([134] * 20) == (6, 134), "gives up"
long_runs = [t for i in range(8) for t in [i * 1000 + 700]]
assert run([139] * 7 + [0], long_runs) == (8, 0), "rare crashes never use up the tries"
for name in ("rc.sh", "chkfixsd.sh", "formatsd.sh"):
    text = (ROOT / "mkapp/app/script" / name).read_text()
    assert "/mnt/app/script/run_record.sh" in text and "record/record &" not in text, name
print("run_record: crash, quit, already running, cannot start and give-up cases passed")
