#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdbool.h>
#include <stdint.h>

#include <lvgl/lvgl.h>

#include "ui/page_common.h"

typedef struct {
    lv_obj_t *bar;
    int start;
    int val;
    int step; // fill rate in tenths of a percent per ~100ms tick; 0 = default (40). Smaller = slower.
} progress_bar_t;

extern progress_bar_t progress_bar;

void main_menu_init();
void main_menu_update();
void main_menu_show(bool is_show);
bool main_menu_is_shown(void);

void menu_nav(uint8_t key);

void submenu_enter();
void submenu_exit();
// Same as submenu_exit, but first gives the current page's on_back hook a
// chance to absorb the event (used by Scan Now to switch RESULTS->IDLE
// instead of leaving the page entirely).
bool submenu_back();
void submenu_roller(uint8_t key);
void submenu_roller_no_selection_change(uint8_t key);
void submenu_click(void);
void submenu_right_button(bool is_short);
void progress_bar_update();

#ifdef __cplusplus
}
#endif
