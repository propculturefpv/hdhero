#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include "lvgl/lvgl.h"

// Of the OSD over the video. All other styles are in rust/app/src/ui/style.rs.
extern lv_style_t style_osd;

int style_init(void);

#ifdef __cplusplus
}
#endif
