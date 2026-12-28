#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <lvgl/lvgl.h>

#include "ui/ui_main_menu.h"

#define CURRENT_VER_MAX (128)
#define COMMIT_VER_MAX  (10)

typedef struct {
    uint8_t rx0;
    uint8_t rx1;
    uint8_t va;
    uint8_t app_major;
    uint8_t app_minor;
    uint8_t app_patch;
    char commit[COMMIT_VER_MAX];
    char current[CURRENT_VER_MAX];
} sys_version_t;

int generate_current_version(sys_version_t *sys_ver);

void *thread_version(void *ptr);

#ifdef __cplusplus
}
#endif
