#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "core/msp_displayport.h"

// Saves the flight controller OSD as text next to each recording, as a .srt
// subtitle file with the same name. Most video players pick it up by themselves.

typedef struct {
    char clip[256];
    unsigned count;
    bool created;
    uint32_t cue_start_ms, last_ms, flushed_ms;
    char cue[1024];
    char pending[8192];
    size_t pending_len;
} srt_writer_t;

// The readable part of an OSD screen: one line per row, symbols dropped or
// spelled out. An empty string when there is nothing to read.
void srt_render(uint16_t osd[HD_VMAX][HD_HMAX], const char *fc, char *out, size_t size);
// Call about once a second. clip is NULL when not recording.
void srt_update(srt_writer_t *w, const char *clip, uint32_t elapsed_ms, const char *text);

void *thread_telemetry_srt(void *unused);
