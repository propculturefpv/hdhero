#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include "defines.h"
#include "ui/ui_style.h"

#define SETTING_INI_VERSION 1
#ifndef EMULATOR_BUILD
#define SETTING_INI "/mnt/app/setting.ini"
#else
#define SETTING_INI "setting.ini"
#endif
#define REC_CONF "/mnt/app/app/record/confs/record.conf"

// Rows of a settings page. The Record page has the most, with its note.
#define MAX_PANELS 13

typedef enum {
    SOURCE_HDZERO = 0,
    SOURCE_HDMI_IN = 1,
    SOURCE_AV_IN = 2,
    SOURCE_AV_MODULE = 3
} source_t;

typedef struct _source_info {
    source_t source;
    uint8_t hdmi_in_status; // 0=not detected, 1= detected
    uint8_t av_in_status;   // 0=not detected, 1= detected
    uint8_t av_bay_status;  // 0=not detected, 1= detected
} source_info_t;

extern bool g_sdcard_enable;
extern bool g_sdcard_ready;
extern bool g_sdcard_det_req;
extern bool g_autoscan_exit;
extern bool g_scanning;
extern bool g_latency_locked;
extern source_info_t g_source_info;

#ifdef __cplusplus
}
#endif
