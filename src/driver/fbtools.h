/********************************
  File name : fbtools.h
  */

#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdint.h>
#include <stdio.h>

// Goggle-only: the Linux framebuffer. Emulator builds render via SDL and never
// include this header (guarded in ui/display.rs), so there is no non-Linux variant.
#include <linux/fb.h>
typedef struct fbdev {
    int fb;
    unsigned long fb_mem_offset;
    void *fb_mem;
    struct fb_fix_screeninfo fb_fix;
    struct fb_var_screeninfo fb_var;
    char dev[20];
} FBDEV, *PFBDEV;

int fb_open(PFBDEV pFbdev);
void fb_sync(PFBDEV pFbdev);

#ifdef __cplusplus
}
#endif
