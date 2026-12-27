// Tells the pilot, once per boot until dismissed, whose firmware this is.
#include "ui/ui_fw_notice.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>

#include "../conf/ui.h"

#include "core/app_state.h"
#include "core/common.hh"
#include "core/product.h"
#include "core/settings.h"
#include "core/startup_screen.h"
#include "lang/language.h"
#include "ui/page_common.h"
#include "ui/ui_main_menu.h"
#include "util/time.h"

extern pthread_mutex_t lvgl_mutex;

#define FW_NOTICE_MS 10000

static lv_obj_t *popup;
static lv_obj_t *popup_btn[2]; // 0 = Exit, 1 = Do Not Show Again
static int popup_sel;
static atomic_bool popup_up;

static void popup_apply_focus(void) {
    for (int i = 0; i < 2; i++) {
        const bool focused = i == popup_sel;
        lv_obj_set_style_bg_color(popup_btn[i], lv_color_hex(focused ? THEME_ACCENT : THEME_BUTTON), 0);
        lv_obj_set_style_text_color(popup_btn[i], focused ? lv_color_black() : lv_color_white(), 0);
    }
}

static lv_obj_t *popup_label(const char *text, uint32_t color) {
    lv_obj_t *l = lv_label_create(popup);
    lv_label_set_text(l, text);
    lv_label_set_long_mode(l, LV_LABEL_LONG_WRAP);
    lv_obj_set_width(l, lv_pct(100));
    lv_obj_set_style_text_font(l, UI_PAGE_TEXT_FONT, 0);
    lv_obj_set_style_text_color(l, lv_color_hex(color), 0);
    return l;
}

static lv_obj_t *popup_button(lv_obj_t *parent, const char *text) {
    lv_obj_t *b = lv_obj_create(parent);
    lv_obj_set_size(b, LV_SIZE_CONTENT, LV_SIZE_CONTENT);
    lv_obj_clear_flag(b, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_style_radius(b, 4, 0);
    lv_obj_set_style_border_width(b, 0, 0);
    lv_obj_set_style_pad_hor(b, 24, 0);
    lv_obj_set_style_pad_ver(b, 12, 0);
    lv_obj_t *l = lv_label_create(b);
    lv_label_set_text(l, text);
    lv_obj_set_style_text_font(l, UI_PAGE_TEXT_FONT, 0);
    return b;
}

static void popup_create(void) {
    const bool big = lv_disp_get_hor_res(NULL) >= 1600;

    popup = lv_obj_create(lv_layer_top());
    lv_obj_set_size(popup, big ? 1000 : 760, LV_SIZE_CONTENT);
    lv_obj_clear_flag(popup, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_bg_color(popup, lv_color_hex(THEME_PANEL), 0);
    lv_obj_set_style_bg_opa(popup, LV_OPA_COVER, 0);
    lv_obj_set_style_border_color(popup, lv_color_hex(THEME_ACCENT), 0);
    lv_obj_set_style_border_width(popup, 3, 0);
    lv_obj_set_style_radius(popup, 4, 0);
    lv_obj_set_style_pad_all(popup, big ? 32 : 24, 0);
    lv_obj_set_style_pad_row(popup, big ? 20 : 14, 0);
    lv_obj_set_flex_flow(popup, LV_FLEX_FLOW_COLUMN);
    lv_obj_center(popup);

    popup_label(PRODUCT_NAME " " PRODUCT_VERSION, THEME_ACCENT);
    popup_label(_lang(PRODUCT_DISCLAIMER), 0xffffff);
    if (PRODUCT_URL[0])
        popup_label(PRODUCT_URL, 0xffffff);

    lv_obj_t *row = lv_obj_create(popup);
    lv_obj_set_size(row, lv_pct(100), LV_SIZE_CONTENT);
    lv_obj_clear_flag(row, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_bg_opa(row, LV_OPA_TRANSP, 0);
    lv_obj_set_style_border_width(row, 0, 0);
    lv_obj_set_style_pad_all(row, 0, 0);
    lv_obj_set_style_pad_column(row, 16, 0);
    lv_obj_set_flex_flow(row, LV_FLEX_FLOW_ROW_WRAP);
    popup_btn[0] = popup_button(row, _lang("Exit"));
    popup_btn[1] = popup_button(row, _lang("Do Not Show Again"));

    popup_sel = 0;
    popup_apply_focus();
    atomic_store(&popup_up, true);
}

static void popup_destroy(void) {
    if (popup) {
        lv_obj_del(popup);
        popup = NULL;
    }
    atomic_store(&popup_up, false);
}

bool fw_notice_popup_active(void) {
    return atomic_load(&popup_up);
}

// setting.ini: [notice] unofficial_seen=true after "Do Not Show Again".
void fw_notice_tick(void) {
    static bool done;
    static bool shown;
    static uint32_t shown_at;
    if (done || g_init_done == 0 || startup_screen_active())
        return;

    const bool in_menu = main_menu_is_shown() && g_app_state != APP_STATE_VIDEO;
    if (!popup) {
        // Shown once: a closed popup means a key press ended it. When the
        // goggles start on video, wait for the menu; never cover the picture.
        if (shown) {
            done = true;
        } else if (in_menu) {
            if (settings_get_bool("notice", "unofficial_seen", false)) {
                done = true;
            } else {
                popup_create();
                shown = true;
                shown_at = time_ms();
            }
        }
    } else if (!in_menu || time_ms() - shown_at >= FW_NOTICE_MS) {
        popup_destroy();
        done = true;
    }
}

bool fw_notice_handle_key(fw_notice_key_t key) {
    pthread_mutex_lock(&lvgl_mutex);
    const bool handled = popup != NULL;
    if (handled) {
        if (key == FW_NOTICE_KEY_UP || key == FW_NOTICE_KEY_DOWN) {
            popup_sel = !popup_sel;
            popup_apply_focus();
        } else {
            if (key == FW_NOTICE_KEY_CLICK && popup_sel == 1)
                settings_put_bool("notice", "unofficial_seen", true);
            popup_destroy();
        }
    }
    pthread_mutex_unlock(&lvgl_mutex);
    return handled;
}
