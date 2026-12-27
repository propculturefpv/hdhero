#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdbool.h>

#include <lvgl/lvgl.h>

typedef enum {
    FW_NOTICE_KEY_UP,
    FW_NOTICE_KEY_DOWN,
    FW_NOTICE_KEY_CLICK,
    FW_NOTICE_KEY_BACK,
} fw_notice_key_t;

// Every main loop pass, with lvgl_mutex held. Shows the popup over the menu for
// ten seconds, once per boot.
void fw_notice_tick(void);

// While the popup is up it owns the dial and the left button.
bool fw_notice_popup_active(void);
bool fw_notice_handle_key(fw_notice_key_t key);

#ifdef __cplusplus
}
#endif
