#!/usr/bin/env python3
"""Make short H.264 and H.265 clips for feed.c.   make_clips.py FOLDER"""
import re
import struct
import subprocess
import sys
from pathlib import Path


def nals(stream):
    starts = [m.end() for m in re.finditer(b"\0\0\1", stream)]
    ends = [m.start() for m in re.finditer(b"\0?\0\0\1", stream)][1:] + [len(stream)]
    return [stream[a:b] for a, b in zip(starts, ends)]


def main():
    out = Path(sys.argv[1])
    for codec, encoder, options in (("h264", "libx264", ["-x264-params", "keyint=30:bframes=0:sliced-threads=0:threads=1"]),
                                    ("h265", "libx265", ["-x265-params", "keyint=30:bframes=0:pools=1:frame-threads=1:log-level=0:info=0"])):
        stream = subprocess.run(
            ["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30", "-t", "4", "-pix_fmt", "yuv420p",
             "-c:v", encoder, "-b:v", "3M", *options, "-f", "hevc" if codec == "h265" else codec, "-"],
            check=True, capture_output=True).stdout
        frames, headers = [], b""
        for nal in nals(stream):
            kind = nal[0] & 31 if codec == "h264" else nal[0] >> 1 & 63
            if kind in ((7, 8) if codec == "h264" else (32, 33, 34)):
                headers += b"\0\0\0\1" + nal
            elif kind in ((1, 5) if codec == "h264" else range(32)):
                key = kind == 5 if codec == "h264" else kind >= 16
                if key:
                    frames.append((4, headers))
                    headers = b""
                frames.append((1 if key else 2, b"\0\0\0\1" + nal))
        assert len(frames) > 120 and frames[0][0] == 4 and frames[0][1]
        (out / (codec + ".clip")).write_bytes(b"".join(struct.pack("<BI", k, len(d)) + d for k, d in frames))


main()
