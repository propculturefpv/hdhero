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

// For the tests. How many answers the question has that is in front of the page,
// 0 without one; whether that is the page with this name; and its rows.
int submenu_question(void);
bool submenu_is(const char *name);
int submenu_row(void);
int submenu_row_count(void);
// How many pages are open, 0 or 1; how often one was left; the list and its row.
int menu_pages_open(void);
int menu_pages_left(void);
bool menu_list_is_shown(void);
int menu_selected(void);

#ifdef __cplusplus
}
#endif
