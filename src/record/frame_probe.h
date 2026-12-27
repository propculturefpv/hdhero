#pragma once

// Where is the picture inside a raw captured frame? For the "squashed with
// green fill" analog recordings (Ripples issue #4); see docs/analog-dvr.md.
// NV21 memory that nothing wrote to is all zeros, and that displays as green.
#include <stdint.h>

#define FRAME_PROBE_STEP 8 // Look at every 8th pixel of every 8th row.

typedef struct {
    int left, top, right, bottom; // Box around the picture, to the nearest step. -1 = none.
    int green, black;             // Percent of the frame.
} FrameProbe_t;

static inline FrameProbe_t frame_probe(const uint8_t *luma, const uint8_t *chroma, int stride, int width, int height) {
    FrameProbe_t probe = {.left = -1, .top = -1, .right = -1, .bottom = -1};
    int green = 0, black = 0, total = 0;
    for (int row = 0; row < height; row += FRAME_PROBE_STEP) {
        const uint8_t *y = luma + row * stride, *vu = chroma + row / 2 * stride;
        for (int col = 0; col < width; col += FRAME_PROBE_STEP) {
            total++;
            if (vu[col] < 16 && vu[col + 1] < 16) {
                green++;
            } else if (y[col] < 24) {
                black++;
            } else {
                if (probe.top < 0) probe.top = row;
                probe.bottom = row;
                if (probe.left < 0 || col < probe.left) probe.left = col;
                if (col > probe.right) probe.right = col;
            }
        }
    }
    if (total) {
        probe.green = green * 100 / total;
        probe.black = black * 100 / total;
    }
    return probe;
}
