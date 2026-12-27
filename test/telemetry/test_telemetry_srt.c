#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "ui/page_common.h"
#include "core/dvr.h"
#include "core/settings.h"
#include "core/telemetry_srt.h"
#include "record/rolling.h"

// Only the thread uses these, and it does not run here.
setting_t g_setting;
source_info_t g_source_info;
uint16_t fc_osd[HD_VMAX][HD_HMAX];
uint16_t last_rcv_seconds0;
char fc_variant[5];
uint32_t time_s() { return 1; }
bool dvr_current_clip(char *path, size_t size, uint32_t *elapsed_ms) { return false; }
int log_printf(const char *file, const char *func, int line, const int level, const char *fmt, ...) { return 0; }

static uint16_t osd[HD_VMAX][HD_HMAX];

static void blank(void) {
    for (int i = 0; i < HD_VMAX * HD_HMAX; i++)
        osd[i / HD_HMAX][i % HD_HMAX] = ' ';
}
static void put(int row, int col, const char *s) {
    while (*s) osd[row][col++] = (uint8_t)*s++;
}
static const char *slurp(const char *path) {
    static char buf[65536];
    FILE *f = fopen(path, "r");
    if (!f) return NULL;
    buf[fread(buf, 1, sizeof(buf) - 1, f)] = '\0';
    fclose(f);
    return buf;
}
static void touch(const char *path) { fclose(fopen(path, "w")); }

int main(void) {
    char text[1024];
    blank();
    srt_render(osd, "BTFL", text, sizeof(text));
    assert(!text[0]);

    put(0, 1, "16.8\x06");
    put(0, 40, "\x01" "98");
    put(5, 20, "\x72\x73\x74"); // crosshair
    put(9, 3, "A<B>");
    osd[17][2] = 0x100 + 'X'; // a coloured letter in Betaflight, a symbol in INAV
    srt_render(osd, "BTFL", text, sizeof(text));
    assert(!strcmp(text, "16.8V  RSSI 98\nA B\nX"));
    srt_render(osd, "INAV", text, sizeof(text));
    assert(!strcmp(text, "16.8  98\nA B"));

    // A full screen of the longest symbol must stay inside both buffers.
    for (int i = 0; i < HD_VMAX * HD_HMAX; i++) osd[i / HD_HMAX][i % HD_HMAX] = 0x01;
    srt_render(osd, "BTFL", text, sizeof(text));
    assert(strlen(text) < sizeof(text));

    char dir[] = "/tmp/srt-XXXXXX", a[64], b[64], a_srt[64], b_srt[64], pack[64];
    assert(mkdtemp(dir));
    snprintf(pack, sizeof(pack), "%s/", dir);
    snprintf(a, sizeof(a), "%s/hdz_0001.ts", dir);
    snprintf(b, sizeof(b), "%s/hdz_0002.mp4", dir);
    snprintf(a_srt, sizeof(a_srt), "%s/hdz_0001.srt", dir);
    snprintf(b_srt, sizeof(b_srt), "%s/hdz_0002.srt", dir);
    touch(a);
    touch(b);

    static srt_writer_t w;
    srt_update(&w, NULL, 0, "");
    srt_update(&w, a, 0, "one");
    srt_update(&w, a, 1000, "one");
    srt_update(&w, a, 2000, "two");
    srt_update(&w, a, 3000, ""); // link lost
    srt_update(&w, a, 3661001, "three");
    srt_update(&w, b, 0, "four"); // next segment
    assert(!strcmp(slurp(a_srt), "1\n00:00:00,000 --> 00:00:02,000\none\n\n"
                                 "2\n00:00:02,000 --> 00:00:03,000\ntwo\n\n"
                                 "3\n01:01:01,001 --> 01:01:01,501\nthree\n\n"));
    srt_update(&w, NULL, 0, "");
    assert(!strcmp(slurp(b_srt), "1\n00:00:00,000 --> 00:00:00,500\nfour\n\n"));

    // Long recordings: every cue arrives, whole, however often it is flushed.
    for (int i = 0; i < 600; i++) {
        memset(text, 'x', 900);
        snprintf(text + 900, sizeof(text) - 900, "%d", i);
        srt_update(&w, b, i * 1000, i < 60 ? text : "short");
    }
    srt_update(&w, NULL, 0, "");
    assert(strstr(slurp(b_srt), "\n61\n00:01:00,000 --> 00:09:59,500\nshort\n"));

    // No telemetry: no file.
    unlink(b_srt);
    srt_update(&w, b, 0, "");
    srt_update(&w, b, 20000, "");
    srt_update(&w, NULL, 0, "");
    assert(access(b_srt, F_OK));

    // Card pulled out: nothing is written where it used to be.
    unlink(b);
    srt_update(&w, b, 0, "lost");
    srt_update(&w, NULL, 0, "");
    assert(access(b_srt, F_OK));

    // Rolling recording takes the subtitles away with their clip.
    assert(!rolling_delete_clip(pack, "hdz_0001.ts"));
    assert(access(a_srt, F_OK));
    assert(!rmdir(dir));
    puts("telemetry subtitles: text, timing, segments, lost card and cleanup passed");
    return 0;
}
