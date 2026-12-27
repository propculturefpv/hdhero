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

elrs_header = (ROOT / "src/core/elrs.h").read_text()
types = elrs_header[elrs_header.index("typedef enum {"):elrs_header.index("typedef enum {\n    AWAIT_SUCCESS")]
parser = prelude + types + r"""
#define HD_VMAX 18
#define HD_HMAX 50
static mspState_e input_state;
static uint16_t offset;
static uint8_t input_buffer[MSP_PORT_INBUF_SIZE], crc;
static mspPacket_t packet;
static int processed;
static uint16_t elrs_osd[HD_VMAX][HD_HMAX];
static uint16_t elrs_osd_overlay[HD_VMAX][HD_HMAX];
static void msp_process_packet(void) { processed++; }
static void elrs_clear_osd(void) { memset(elrs_osd_overlay, 0, sizeof(elrs_osd_overlay)); }
static void osd_signal_update(void) {}
"""
parser += function("src/core/elrs.c", "uint8_t msp_crc8_dvb_s2(")
parser += function("src/core/elrs.c", "bool esp32_handler_process_byte(")
parser += function("src/core/elrs.c", "static void handle_osd(uint8_t payload[]")
parser += r"""
static void frame_header(unsigned size) {
    uint8_t header[] = {'$', 'X', '<', 0, 0, 0, size & 255, size >> 8};
    input_state = MSP_IDLE;
    for (unsigned i = 0; i < sizeof(header); i++) esp32_handler_process_byte(header[i]);
}
int main(int argc, char **argv) {
    assert(argc == 2);
    if (!strcmp(argv[1], "parser")) {
        frame_header(65); assert(input_state == MSP_IDLE);
        frame_header(65535); assert(input_state == MSP_IDLE);
        for (unsigned size = 0; size <= 64; size += 64) {
            frame_header(size);
            for (unsigned i = 0; i < size; i++) esp32_handler_process_byte(1);
            assert(input_state == MSP_CHECKSUM_V2_NATIVE);
            esp32_handler_process_byte(crc);
        }
        assert(processed == 2);
    } else {
        uint8_t empty[] = {3};
        handle_osd(empty, 0);
        for (unsigned size = 1; size < 4; size++) {
            uint8_t *short_payload = malloc(size);
            memset(short_payload, 3, size);
            handle_osd(short_payload, size);
            free(short_payload);
        }
        uint8_t invalid_row[] = {3, HD_VMAX, 0, 0, 'A'};
        uint8_t invalid_col[] = {3, 0, HD_HMAX, 0, 'A'};
        uint8_t large_coords[] = {3, 255, 255, 0, 'A'};
        handle_osd(invalid_row, sizeof(invalid_row));
        handle_osd(invalid_col, sizeof(invalid_col));
        handle_osd(large_coords, sizeof(large_coords));
        for (unsigned row = 0; row < HD_VMAX; row++)
            for (unsigned col = 0; col < HD_HMAX; col++) assert(elrs_osd_overlay[row][col] == 0);
        uint8_t valid[] = {3, HD_VMAX - 1, HD_HMAX - 1, 1, 'A', 'B'};
        handle_osd(valid, sizeof(valid));
        assert(elrs_osd_overlay[HD_VMAX - 1][HD_HMAX - 1] == 'A' + 256);
    }
    return 0;
}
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
    for name, source, cases in [("elrs", parser, ["parser", "osd"]),
                                ("names", names, ["names"])]:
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
