#include "telemetry_srt.h"

#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include <log/log.h>

#include "ui/page_common.h"
#include "core/dvr.h"
#include "core/settings.h"
#include "util/time.h"

// Write to the card in batches, to stay out of the recorder's way.
#define FLUSH_EVERY_MS 10000
#define STALE_AFTER_S  3

// Betaflight's font keeps letters and digits at their ASCII codes and puts its
// own symbols everywhere else. Spell out the ones that carry meaning.
static const char *betaflight_symbol(uint8_t ch) {
    switch (ch) {
    case 0x01: return "RSSI ";
    case 0x06: return "V";
    case 0x07: return "MAH";
    case 0x0C: return "M";
    case 0x0D: return "F";
    case 0x0E: return "C";
    case 0x0F: return "FT";
    case 0x11: return "HOME ";
    case 0x1E: return "SAT ";
    case 0x7A: return "TEMP ";
    case 0x7B: return "LQ ";
    case 0x7D: return "KM";
    case 0x7E: return "MI";
    case 0x7F: return "ALT ";
    case 0x89: return "LAT ";
    case 0x98: return "LON ";
    case 0x9A: return "A";
    case 0x9B: return "ON ";
    case 0x9C: return "FLY ";
    case 0x9D: return "MPH";
    case 0x9E: return "KPH";
    default: return " ";
    }
}

void srt_render(uint16_t osd[HD_VMAX][HD_HMAX], const char *fc, char *out, size_t size) {
    const bool betaflight = !strncmp(fc, "BTFL", 4);
    size_t used = 0;
    out[0] = '\0';
    for (int row = 0; row < HD_VMAX; row++) {
        char line[HD_HMAX * 5 + 1];
        size_t len = 0;
        int spaces = 0;
        for (int col = 0; col < HD_HMAX; col++) {
            uint16_t ch = osd[row][col];
            if (betaflight) ch &= 0xFF; // The other font pages are the same symbols in colour.
            char ascii[2] = {(char)ch, '\0'};
            const char *text = ascii;
            if (ch < 0x20 || ch > 0x5F)
                text = betaflight ? betaflight_symbol(ch) : " ";
            else if (ch == '<' || ch == '>') // Players would read these as markup.
                text = " ";
            for (; *text; text++) {
                if (*text == ' ') {
                    spaces++;
                    continue;
                }
                // Keep neighbours apart, but not at their distance on screen.
                for (int i = 0; len && i < spaces && i < 2; i++)
                    line[len++] = ' ';
                spaces = 0;
                line[len++] = *text;
            }
        }
        if (!len || used + len + 2 > size)
            continue;
        if (used)
            out[used++] = '\n';
        memcpy(out + used, line, len);
        used += len;
        out[used] = '\0';
    }
}

static void flush(srt_writer_t *w) {
    if (!w->pending_len)
        return;
    char path[sizeof(w->clip) + 4];
    snprintf(path, sizeof(path), "%s", w->clip);
    char *dot = strrchr(path, '.');
    if (!dot || strchr(dot, '/'))
        dot = path + strlen(path);
    strcpy(dot, ".srt");
    // No clip means the card is gone: do not fill the folder it was mounted on.
    FILE *file = access(w->clip, F_OK) ? NULL : fopen(path, w->created ? "a" : "w");
    if (file) {
        fwrite(w->pending, 1, w->pending_len, file);
        if (fclose(file))
            LOGE("Could not write %s", path);
        w->created = true;
    }
    w->pending_len = 0;
}

static void end_cue(srt_writer_t *w, uint32_t end_ms) {
    if (!w->cue[0])
        return;
    char entry[sizeof(w->cue) + 64];
    const uint32_t a = w->cue_start_ms, b = end_ms;
    const int len = snprintf(entry, sizeof(entry), "%u\n%02u:%02u:%02u,%03u --> %02u:%02u:%02u,%03u\n%s\n\n", ++w->count,
                             a / 3600000, a / 60000 % 60, a / 1000 % 60, a % 1000,
                             b / 3600000, b / 60000 % 60, b / 1000 % 60, b % 1000, w->cue);
    if (w->pending_len + len > sizeof(w->pending))
        flush(w);
    memcpy(w->pending + w->pending_len, entry, len);
    w->pending_len += len;
    w->cue[0] = '\0';
}

void srt_update(srt_writer_t *w, const char *clip, uint32_t elapsed_ms, const char *text) {
    if (!clip || strcmp(clip, w->clip)) {
        end_cue(w, w->last_ms + 500);
        flush(w);
        memset(w, 0, sizeof(*w));
        if (!clip)
            return;
        snprintf(w->clip, sizeof(w->clip), "%s", clip);
    }
    if (strcmp(text, w->cue)) {
        end_cue(w, elapsed_ms);
        snprintf(w->cue, sizeof(w->cue), "%s", text);
        w->cue_start_ms = elapsed_ms;
    }
    w->last_ms = elapsed_ms;
    if (elapsed_ms - w->flushed_ms >= FLUSH_EVERY_MS) {
        flush(w);
        w->flushed_ms = elapsed_ms;
    }
}

void *thread_telemetry_srt(void *unused) {
    (void)unused;
    static srt_writer_t writer;
    for (;;) {
        char clip[sizeof(writer.clip)], text[sizeof(writer.cue)] = "";
        uint32_t elapsed_ms = 0;
        const bool on = g_setting.record.osd_subtitles && dvr_current_clip(clip, sizeof(clip), &elapsed_ms);
        const uint16_t age = (uint16_t)time_s() - last_rcv_seconds0;
        if (on && g_source_info.source == SOURCE_HDZERO && age < STALE_AFTER_S)
            srt_render(fc_osd, fc_variant, text, sizeof(text));
        srt_update(&writer, on ? clip : NULL, elapsed_ms, text);
        usleep(1000000);
    }
    return NULL;
}
