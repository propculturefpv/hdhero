// The dial and the buttons in every part of the app: 60000 turns, clicks and
// presses. expected/ was recorded from input_device.c.
#include "../source/app.h"
#include "core/battery.h"
#include "core/elrs.h"
#include "core/input_device_internal.h"
#include "core/sleep_mode.h"
#include "driver/beep.h"
#include "ui/page_playback.h"
#include "ui/page_source.h"
#include "ui/ui_fw_notice.h"
#include "ui/ui_osd_element_pos.h"

atomic_int g_init_done = 1;
app_state_t g_app_state;
bool g_scanning, g_autoscan_exit;
uint8_t channel_osd_sent, channel_osd_preview_proto, channel_osd_preview_band;
static bool detecting, blocked, popup, yes[8];
static int found;

static int answer(int which, const char *what) { return call("%s: %d", what, yes[which]), yes[which]; }

void app_state_push(app_state_t state) { call("state %d", g_app_state = state); }
void app_switch_to_menu() { call("to menu"), g_app_state = APP_STATE_MAINMENU; }
void app_exit_menu() { call("to video"); }
void app_switch_to_analog(bool av_in) { call("to analog %d channel %d", av_in, g_setting.source.analog_channel); }
void app_switch_to_hdzero(bool is_default) { call("to HDZero band %d channel %d", g_setting.source.hdzero_band, g_setting.scan.channel); }
void hdzero_switch_channel(int channel) { call("tune %d %d", g_setting.source.hdzero_band, channel); }
void HDZero_open(int bw) { call("open %d", bw); }
static void analog_tune(int to) { call("analog tune %d", to); }
rtc6715_t rtc6715 = {.set_ch = analog_tune};
scan_result_t scan_probe_both(const scan_freq_entry_t *entry) {
    call("probe %d", entry->freq_mhz);
    return (scan_result_t){.protocol = found};
}
bool osd_is_detecting(void) { return detecting; }
void osd_toggle() { call("osd toggle"); }
bool dvr_input_blocked(void) { return blocked; }
void dvr_toggle() { call("dvr toggle"); }
void step_topfan() { call("fan"); }
void ht_set_center_position() { call("center"); }
void source_cycle() { call("cycle"); }
void source_toggle() { call("toggle"); }
bool source_switch_settling(void) { return answer(0, "settling"); }
bool fw_notice_popup_active(void) { return popup; }
bool fw_notice_handle_key(fw_notice_key_t key) { return call("notice %d", key), yes[1]; }
void ui_osd_element_pos_cancel_and_hide() { call("cancel"); }
int ui_osd_element_pos_handle_input(int key) { return call("element %d", key), yes[2]; }
uint8_t ims_key(uint8_t key) { return call("image %d", key), yes[3]; }
void pb_key(uint8_t key) { call("playback %d", key); }
void wake_up() { call("wake"); }
bool submenu_back() { return answer(4, "back"); }
void submenu_enter() { call("enter"); }
void submenu_click(void) { call("click"); }
void submenu_roller(uint8_t key) { call("roller %d", key); }
void submenu_roller_no_selection_change(uint8_t key) { call("item %d", key); }
void submenu_right_button(bool is_short) { call("right %d", is_short); }
void main_menu_show(bool on) { call("menu %d", on); }
bool main_menu_is_shown(void) { return yes[5]; }
void menu_nav(uint8_t key) { call("nav %d", key); }
void autoscan_exit(void) { call("no autoscan"); }
bool battery_alert_ack(void) { return answer(6, "battery"); }
bool msp_channel_update() { return answer(7, "send"); }
void vtx_sent_osd_show(bool deliberate) { call("sent %d", deliberate), channel_osd_sent = 5; }
void beep_dur(int ms) { call("beep %d", ms); }

static void change(void) {
    static const app_state_t states[] = {APP_STATE_VIDEO, APP_STATE_VIDEO, APP_STATE_VIDEO, APP_STATE_VIDEO, APP_STATE_VIDEO,
                                         APP_STATE_VIDEO, APP_STATE_MAINMENU, APP_STATE_SUBMENU, APP_STATE_PLAYBACK,
                                         APP_STATE_SUBMENU_ITEM_FOCUSED, APP_STATE_IMS, APP_STATE_OSD_ELEMENT_PREV,
                                         APP_STATE_WIFI, APP_STATE_USER_INPUT_DISABLED, APP_STATE_SLEEP};
    g_app_state = states[next(15)];
    g_source_info.source = next(4) ? next(2) * SOURCE_AV_MODULE : (source_t)next(4);
    g_setting.source.auto_protocol_detect = next(2);
    g_setting.source.analog_module = next(4) == 0;
    g_setting.source.hdzero_bw = next(3);
    g_setting.source.hdzero_band = next(2);
    g_setting.source.analog_channel = 1 + next(48);
    g_setting.scan.channel = 1 + next(g_setting.source.hdzero_band ? 8 : 12);
    g_setting.elrs.auto_send_vtx = next(2);
    g_setting.ease.no_dial = next(8) == 0;
    g_scanning = next(12) == 0;
    g_init_done = next(12) ? 1 : (int)next(3) - 1;
    blocked = next(15) == 0;
    detecting = next(15) == 0;
    popup = next(12) == 0;
    btn_click_callback = next(2) ? osd_toggle : source_toggle;
    btn_press_callback = next(2) ? app_switch_to_menu : step_topfan;
    rbtn_click_callback = (void (*[])()){dvr_toggle, source_cycle, source_toggle}[next(3)];
    rbtn_press_callback = next(2) ? step_topfan : osd_toggle;
    rbtn_double_click_callback = next(2) ? ht_set_center_position : dvr_toggle;
    if (next(3) == 0) exit_tune_channel();
    printf("- state %d source %d dual %d module %d band %d channel %d analog %d no dial %d\n", g_app_state, g_source_info.source,
           g_setting.source.auto_protocol_detect, g_setting.source.analog_module, g_setting.source.hdzero_band,
           g_setting.scan.channel, g_setting.source.analog_channel, g_setting.ease.no_dial);
}

static void step(int what) {
    switch (what) {
    case 0: case 1: case 2: case 3: puts("up"); roller_up(); break;
    case 4: case 5: case 6: case 7: puts("down"); roller_down(); break;
    case 8: case 9: puts("click"); btn_click(); break;
    case 10: puts("press"); btn_press(); break;
    case 11: case 12:
        what = next(3);
        printf("right %d\n", what);
        rbtn_click(what);
        break;
    case 13: btn_value = !btn_value; break;
    case 14: tune_channel_confirm(); break;
    case 15: tune_channel(next(8)); break;
    default:
        for (int i = next(40); i >= 0; i--) tune_channel_timer();
    }
}

int main(void) {
    freeze_time();
    tracing = false;
    setvbuf(stdout, NULL, _IOFBF, 1 << 20);
    g_setting = g_setting_defaults;
    printf("%d %d %d %d %d %d\n", btn_click_callback == osd_toggle, btn_press_callback == app_switch_to_menu,
           rbtn_click_callback == dvr_toggle, rbtn_press_callback == step_topfan,
           rbtn_double_click_callback == ht_set_center_position, roller_callback == tune_channel);
    for (int i = 0; i < 60000; i++) {
        if (i % 40 == 0) change();
        for (int j = 0; j < 8; j++) yes[j] = next(2);
        found = next(3);
        defer = next(12) == 0;
        go_on = NULL;
        step(next(18));
        if (defer && go_on) {
            puts("the recorder has stopped");
            defer = false;
            pthread_mutex_lock(&lvgl_mutex);
            go_on(go_on_with);
            pthread_mutex_unlock(&lvgl_mutex);
        }
        printf("= %d osd %x %d %d %d scroll %d %d %d exit %d\n", g_app_state, channel_osd_mode, channel_osd_preview_proto,
               channel_osd_preview_band, channel_osd_sent, scroll_sim_mode, scroll_sim_mode_pending, scroll_sim_mode_repeat,
               g_autoscan_exit);
        g_autoscan_exit = false;
    }
    fflush(stdout);
    _exit(0);
}
