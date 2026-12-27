#include "../../src/record/frame_probe.h"

#include <assert.h>
#include <stdio.h>
#include <string.h>

enum { W = 1280, H = 720 };
static uint8_t y[W * H], vu[W * H / 2];

static void fill(int left, int top, int right, int bottom, int luma, int chroma) {
    for (int r = top; r < bottom; r++) {
        memset(y + r * W + left, luma, right - left);
        memset(vu + r / 2 * W + left, chroma, right - left);
    }
}

int main(void) {
    fill(0, 0, W, H, 128, 128);
    FrameProbe_t p = frame_probe(y, vu, W, W, H);
    assert(p.left == 0 && p.top == 0 && p.right == 1272 && p.bottom == 712 && !p.green && !p.black);

    fill(0, 480, W, H, 0, 0); // Only 480 lines arrived.
    p = frame_probe(y, vu, W, W, H);
    assert(p.top == 0 && p.bottom == 472 && p.right == 1272 && p.green == 33 && !p.black);

    fill(0, 0, W, H, 16, 128); // A 4:3 picture with black bars is healthy.
    fill(160, 0, 1120, H, 90, 120);
    p = frame_probe(y, vu, W, W, H);
    assert(p.left == 160 && p.right == 1112 && !p.green && p.black == 25);

    fill(0, 0, W, H, 0, 0);
    p = frame_probe(y, vu, W, W, H);
    assert(p.left == -1 && p.top == -1 && p.green == 100);
    puts("frame probe: full, short, 4:3 and empty frames measured");
    return 0;
}
