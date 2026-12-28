#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdbool.h>
#include <stdint.h>

#include <lvgl/lvgl.h>

#include "player/media.h"

uint8_t mplayer_on_key(uint8_t key);

#ifdef __cplusplus
}
#endif
