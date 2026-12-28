#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdbool.h>
#include <stdint.h>

#include "core/settings.h"

extern bool g_bShowIMS;

void ims_init(void);
uint8_t ims_key(uint8_t key);
void ims_update();
void ims_save();
void image_settings_apply(setting_image_source_t source);

void change_oled_brightness(uint8_t key);

#ifdef __cplusplus
}
#endif
