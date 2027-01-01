#!/usr/bin/env python3
"""What a browser does with the web page, and what it must not be able to do.

Shares network and files with the server: /proc/1/root is its container.
"""
import json
import socket
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path("/proc/1/root")
CARD, STATE = HERE / "card", HERE / "tmp"
OK = {"X-Goggles": "1"}


def ask(path, method="GET", headers=OK):
    request = urllib.request.Request("http://127.0.0.1" + path, method=method, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=60) as answer:
            return answer.status, answer.read(), answer.headers
    except urllib.error.HTTPError as e:
        return e.code, e.read(), e.headers


def code(*args, **options):
    return ask(*args, **options)[0]


def files():
    return sorted(clip["file"] for clip in json.loads(ask("/api/clips")[1]))


def pictures(path):
    """One line for each, with its time and the sum of its pixels."""
    text = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-map", "0:v", "-f", "framemd5", "-"],
                          capture_output=True, text=True, check=True).stdout
    return [line.split(",")[-1].strip() for line in text.splitlines() if not line.startswith("#")]


def ask_name(name):
    """The answer that another device in the network gets."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.settimeout(2)
        question = b"".join(bytes([len(part)]) + part.encode() for part in name.split(".")) + b"\0"
        s.sendto(struct.pack(">6H", 7, 0, 1, 0, 0, 0) + question + struct.pack(">2H", 1, 1), ("224.0.0.251", 5353))
        try:
            return s.recv(1500)
        except TimeoutError:
            return None


def test_page():
    for path in ["/", "/style.css", "/page.js", "/player.js", "/medium.woff2", "/bold.woff2", "/icon.svg"]:
        assert code(path) == 200, path
    status = json.loads(ask("/api/status")[1])
    assert status["card"] and not status["recording"] and status["size"] > 0, status
    assert files() == ["damaged.ts", "hdz_001.ts", "hdz_002.ts", "hdz_003.mp4"]


def test_name():
    for _ in range(50):
        if (STATE / "web_page.name").exists():
            break
        time.sleep(0.2)
    assert (STATE / "web_page.name").read_text() == "hdzero.local"


def test_clips():
    for file in ["hdz_001.ts", "hdz_002.ts", "hdz_003.mp4"]:
        seconds = json.loads(ask(f"/about/{file}")[1])["seconds"]
        assert abs(seconds - (12 if "001" in file else 6)) < 0.1, (file, seconds)
        whole = (CARD / file).read_bytes()
        assert ask(f"/file/{file}?save=1")[1] == whole
        status, part, headers = ask(f"/file/{file}", headers={"Range": "bytes=1000-1999"})
        assert status == 206 and part == whole[1000:2000] and headers["Content-Range"] == f"bytes 1000-1999/{len(whole)}"
    assert ask("/picture/hdz_001.ts")[1] == b"picture\n"
    for file in ["hdz_001.ts", "hdz_002.ts"]:
        got = Path("/tmp") / file
        got.write_bytes(ask(f"/play/{file}?from=0")[1])
        assert pictures(got) == pictures(CARD / file), f"{file}: the pictures differ"
        got.write_bytes(ask(f"/play/{file}?from=4")[1])
        assert pictures(got) == pictures(CARD / file)[-len(pictures(got)):], f"{file}: not the end of it"
    assert code("/play/damaged.ts?from=0") == 422


def test_strangers():
    """A page on the internet, open in the same browser."""
    assert code("/api/clips", headers={"Host": "evil.example"}) == 403
    assert code("/api/delete?file=hdz_001.ts", method="POST", headers={}) == 403
    assert code("/api/delete?file=hdz_001.ts") != 200
    assert code("/api/delete?file=hdz_001.ts", method="OPTIONS") == 405
    for path in ["../tmp/web_page.pid", "%2e%2e%2ftmp%2fweb_page.pid", "%2Ftmp%2Fweb_page.pid"]:
        assert code(f"/file/{path}") == 404, path
    assert "hdz_001.ts" in files()


def test_recording():
    (STATE / "record.dat").write_text("1")
    assert json.loads(ask("/api/status")[1])["recording"]
    for path in ["/file/hdz_001.ts", "/play/hdz_001.ts?from=0", "/about/hdz_001.ts"]:
        assert code(path) == 503, path
    for path in ["/api/delete?file=hdz_001.ts", "/api/rename?file=hdz_001.ts&to=new"]:
        assert code(path, method="POST") == 503, path
    (STATE / "record.dat").write_text("0")
    (STATE / "card_busy").touch()
    assert code("/file/hdz_001.ts") == 503
    (STATE / "card_busy").unlink()
    assert code("/file/hdz_001.ts") == 200


def test_changes():
    def post(path):
        return code(path, method="POST")
    assert post("/api/rename?file=hdz_001.ts&to=hdz_002") != 200
    assert post("/api/rename?file=hdz_001.ts&to=..%2Fevil") != 200
    assert post("/api/rename?file=hdz_001.ts&to=final-1") == 200
    assert sorted(path.name for path in CARD.glob("final-1*")) == ["final-1.jpg", "final-1.ts", "final-1.ts.star.txt"]
    assert post("/api/delete?file=final-1.ts") == 200
    assert post("/api/delete?file=final-1.ts") == 404
    assert sorted(path.name for path in CARD.iterdir()) == ["damaged.ts", "hdz_002.ts", "hdz_003.mp4"]


if len(sys.argv) > 1:
    # From a container of its own.
    other, own = ask_name("other.local"), ask_name("hdzero.local")
    is_right = other is None and own is not None and socket.inet_aton(sys.argv[1]) in own
    print("asked from elsewhere: " + ("PASS" if is_right else f"FAIL, {other}, {own}"))
    sys.exit(not is_right)
for _ in range(100):
    if (STATE / "ready").exists():
        break
    time.sleep(0.2)
for name, test in list(globals().items()):
    if name.startswith("test_"):
        test()
        print(f"{name[5:]}: PASS", flush=True)
