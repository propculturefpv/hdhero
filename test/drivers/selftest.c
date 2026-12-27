// Goes through the self test, and to sleep and back, and prints what that does
// to the chips and to the rest of the app.
#include <stdio.h>
#include <string.h>

#include "core/app_state.h"
#include "core/common.hh"
#include "core/dvr.h"
#include "core/input_device.h"
#include "core/msp_displayport.h"
#include "core/self_test.h"
#include "core/settings.h"
#include "core/sleep_mode.h"
#include "driver/dm5680.h"
#include "driver/fans.h"
#include "driver/i2c.h"
#include "driver/mcp3021.h"
#include "driver/screen.h"
#include "goggles.h"
#include "ui/ui_main_menu.h"

// The rest of the app.
app_state_t g_app_state;
source_info_t g_source_info;
setting_t g_setting;
static bool recording;
static void (*go_on)(uintptr_t);
camera_video_t camera_video_snapshot(void) { return (camera_video_t){0}; }
void app_state_push(app_state_t state) {
    trace("app", "state %d", state);
    g_app_state = state;
}
void app_switch_to_menu() { trace("app", "menu"), app_state_push(APP_STATE_MAINMENU); }
void app_exit_menu() { trace("app", "leave the menu"); }
void submenu_exit() { trace("app", "leave the page"); }
void dvr_update_vi_conf(video_resolution_t mode) { trace("dvr", "mode %d", mode); }
void dvr_stop_live(void) { trace("dvr", "stop live"); }
bool dvr_defer_transition(void (*resume)(uintptr_t), uintptr_t argument) {
    go_on = resume;
    return recording;
}
void rbtn_click(right_button_t click) {}
void lqStatistics(void) {}
void recive_one_frame(uint8_t *buffer, uint8_t length) {}
int ini_putl(const char *section, const char *key, long value, const char *file) { return 1; }

static bool good;
static int on_read(int port, int device, int reg) {
    if (port == 2 && device == 0x64 && reg == 0x12)
        return 1; // The second revision.
    if (!good)
        return -1;
    switch (port << 16 | device << 8 | reg) {
    case 1 << 16 | ADDR_IT66121 << 8 | 0x00:
    case 3 << 16 | ADDR_IT66021 << 8 | 0x00:
        return 0x54;
#if defined(HDZGOGGLE)
    case 2 << 16 | ADDR_TP2825 << 8 | 0x00:
        return 0x11;
#else
    case 2 << 16 | ADDR_TP2825 << 8 | 0x0b:
        return 0xd0;
#endif
    case 2 << 16 | 0x64 << 8 | 0x98: // Both DM6302.
    case 2 << 16 | 0x64 << 8 | 0x9c:
        return 0x18;
    case 2 << 16 | 0x64 << 8 | 0x1b:
        return 1;
    }
    return 0;
}

static void on_log(const char *text) {
    if (text[0] == '[')
        trace("log", "%.7s", text);
}

static void show_fans(void) {
    trace("fans", "%d %d %d auto %d set %d %d %d asleep %d", fan_speed.top, fan_speed.left, fan_speed.right, g_setting.fans.auto_mode,
          g_setting.fans.top_speed, g_setting.fans.left_speed, g_setting.fans.right_speed, isSleeping);
}

int main(void) {
    registers = on_read;
    logged = on_log;
    story("self test");
    iic_init();
    uart_init();
    mcp3021_init();
    set_noise(1);
    self_test(); // It is off.
    g_setting.storage.selftest = true;
    for (int i = 0; i < 3; i++) {
        good = i & 1;
        self_test();
    }

    static const app_state_t states[] = {APP_STATE_MAINMENU, APP_STATE_SUBMENU, APP_STATE_VIDEO, APP_STATE_USER_INPUT_DISABLED};
    for (int i = 0; i < 4; i++) {
        story("sleep");
        g_app_state = states[i];
        g_setting.fans.auto_mode = i & 1;
        fans_top_setspeed(2 + i % 3);
        fans_left_setspeed(5 + i);
        fans_right_setspeed(9 - i);
        show_fans();
        recording = i == 1;
        go_sleep();
        if (recording) {
            show_fans();
            recording = false;
            go_on(0);
        }
        show_fans();
        trace("screen", "%d %d", screen_effective_on(), screen_inhibit_active(SCREEN_INHIBIT_SLEEP));
        sleep_reminder();
        recording = i == 2;
        wake_up();
        if (recording) {
            recording = false;
            go_on(0);
        }
        show_fans();
        trace("screen", "%d %d", screen_effective_on(), screen_inhibit_active(SCREEN_INHIBIT_SLEEP));
    }
    putchar('\n');
}
