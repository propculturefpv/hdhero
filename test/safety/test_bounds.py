#!/usr/bin/env python3
"""Compile focused production functions with stubs, without LVGL or hardware."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def function(path, signature):
    source = (ROOT / path).read_text()
    source = re.sub(r"#if defined\(_WIN32\).*?#else\n(.*?)#endif", r"\1", source, flags=re.S)
    start = source.index(signature)
    brace = source.index("{", start)
    depth = 1
    end = brace + 1
    while depth:
        depth += (source[end] == "{") - (source[end] == "}")
        end += 1
    return source[start:end]


prelude = r"""
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <dirent.h>
#include <sys/stat.h>
#include <unistd.h>
#define LOGE(...) ((void)0)
#define le16toh(x) (x)
"""

names = prelude + r"""
#define BASE_CH_NUM 12
#define ANALOG_CHANNEL_NUM 48
#define SETTING_SOURCES_HDZERO_BAND_RACEBAND 0
#define SETTING_SOURCES_HDZERO_BAND_LOWBAND 1
"""
names += function("src/core/osd.c", "char *channel2str(")
names += r"""
int main(void) {
    assert(!strcmp(channel2str(0, 0, 0), "--"));
    assert(!strcmp(channel2str(0, 0, 49), "--"));
    assert(!strcmp(channel2str(0, 0, 255), "--"));
    assert(!strcmp(channel2str(0, 0, 1), "A1"));
    assert(!strcmp(channel2str(0, 0, 48), "L8"));
    assert(!strcmp(channel2str(1, 0, 12), "F4"));
    assert(!strcmp(channel2str(1, 1, 8), "L8"));
    assert(!strcmp(channel2str(1, 255, 1), "--"));
    return 0;
}
"""

failed = []
with tempfile.TemporaryDirectory(prefix="memory-bounds-") as directory:
    path = Path(directory)
    for name, source, cases in [("names", names, ["names"])]:
        cases = [case for case in cases if not sys.argv[1:] or case in sys.argv[1:]]
        if not cases:
            continue
        (path / f"{name}.c").write_text(source)
        subprocess.run([os.environ.get("CC", "cc"), "-std=gnu11", "-g",
                        "-fsanitize=address,undefined", "-fno-omit-frame-pointer",
                        str(path / f"{name}.c"), "-o", str(path / name)], check=True)
        for case in cases:
            result = subprocess.run([str(path / name), case], cwd=path, capture_output=True, text=True)
            print(f"{case}: {'PASS' if result.returncode == 0 else 'FAIL'}")
            if result.returncode:
                failed.append(case)
                print(result.stderr)
if failed:
    raise SystemExit("Failed: " + ", ".join(failed))
