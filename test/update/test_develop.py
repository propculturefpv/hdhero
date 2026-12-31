#!/usr/bin/env python3
"""misc/sd-test/develop.sh: the app from the card gets the recorder from the card.

The recorder of an older firmware has no answers for our app. Only one can run, so
the installed one has to quit first. If it does not, it stays.
"""
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SHELL = ["busybox", "ash"] if shutil.which("busybox") else ["sh"]


def run(has_recorder=True, quits_after=1, has_app=True, made_for="HDZGOGGLE2", goggles="HDZGOGGLE2"):
    """What was started, in this order. The installed recorder quits after so many seconds, or never."""
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        card, app, tools = d / "card", d / "app", d / "tools"
        for folder in (card, app / "app/record", tools):
            folder.mkdir(parents=True)

        def program(path, text):
            path.write_text("#!/bin/sh\n" + text)
            path.chmod(0o755)

        (d / "clock").write_text("0")
        (d / "happened").write_text("")
        program(tools / "pidof", f'[ "$1" = record ] && [ $(cat {d}/clock) -lt {999 if quits_after is None else quits_after} ]\n')
        program(tools / "sleep", f"echo $(($(cat {d}/clock) + $1)) > {d}/clock.new && mv {d}/clock.new {d}/clock\n")
        program(app / "app/record/gogglecmd", f'echo "ask $*" >> {d}/happened\n')
        program(app / "app/HDZGOGGLE", f"echo installed app >> {d}/happened\n")
        if made_for:
            (card / "for-goggles").write_text(made_for + "\n")
        if goggles:
            (app / "platform").write_text(goggles)
        if has_app:
            program(card / "HDZGOGGLE", f"echo app >> {d}/happened\n")
        if has_recorder:
            program(card / "record", f"echo recorder at $(cat {d}/clock) >> {d}/happened\n")
            shutil.copy(ROOT / "mkapp/app/script/run_record.sh", card / "run_record.sh")
        text = (ROOT / "misc/sd-test/develop.sh").read_text()
        (d / "develop.sh").write_text(text.replace("/mnt/extsd", str(card)).replace("/mnt/app", str(app)) + "\nwait\n")
        environment = {"PATH": f"{tools}:/usr/bin:/bin:/usr/sbin:/sbin"}
        # Applets of busybox would go before our tools.
        subprocess.run(["sh", str(d / "develop.sh")], env=environment, check=True, timeout=30)
        return sorted((d / "happened").read_text().splitlines()), (d / "clock").read_text().strip()


assert run() == (["app", "ask -rec quit", "recorder at 1"], "1"), "one that quits"
assert run(quits_after=0) == (["app", "recorder at 0"], "0"), "none is running"
# A request can get lost while it starts. But not one each second: those that are
# left over would end the new recorder.
assert run(quits_after=7) == (["app", "ask -rec quit", "ask -rec quit", "recorder at 7"], "7"), "a slow one"
happened, _ = run(quits_after=None)
assert "app" in happened and not any("recorder" in line for line in happened), "one that never quits stays alone"
assert run(has_recorder=False) == (["app"], "0"), "a card without a recorder"
assert run(has_app=False) == (["installed app"], "0"), "a card without an app keeps all that is installed"
assert run(goggles="HDZBOXPRO") == (["installed app"], "0"), "the card is for other goggles"
assert run(made_for="HDZBOXPRO", goggles="HDZBOXPRO") == run(), "a card for the Box Pro"
assert run(made_for=None) == run(goggles=None) == run(), "a card from before, or goggles that do not say"
print("develop.sh: the recorder is replaced only after the installed one has quit")
