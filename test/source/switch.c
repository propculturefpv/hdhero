// Switching between the menu and the sources, from many starting points.
// expected/switch-* was recorded from app_state.c.
#include "app.h"

atomic_int g_init_done;
progress_bar_t progress_bar;
int valid_channel_tb[BASE_CH_NUM] = {3, 7, 0x85, 11, 0, 2, 4, 6, 8, 9, 10, 1}, user_select_index;
bool g_bShowIMS, g_sdcard_det_req;
static camera_video_t camera;
camera_video_t camera_video_snapshot(void) { return camera; }

void dvr_update_vi_conf(video_resolution_t mode) { call("record %d", mode); }
void dvr_stop_live(void) { call("stop live"); }
void ims_save() { call("save image"); }
void set_slider_value() { call("sliders"); }
void Display_UI() { call("show menu"); }
void image_settings_apply(setting_image_source_t source) { call("image %d", source); }
int lvgl_switch_to_1080p() { return call("1080p"), 0; }
int lvgl_switch_to_720p() { return call("720p"), 0; }
void exit_tune_channel() { call("tuned"); }
void osd_show(bool on) { call("osd %d", on); }
void osd_fhd(uint8_t on) { call("osd fhd %d", on); }
int osd_clear(void) { return call("osd clear"), 0; }
uint32_t lv_timer_handler(void) { return call("draw, osd %d", channel_osd_mode), 0; }
void main_menu_show(bool on) { call("menu %d", on); }
void HDZero_Close() { call("close"); }
void HDZero_open(int bw) { call("open %d", bw); }
void IT66121_init() { call("hdmi out"); }
void IT66121_close() { call("hdmi out off"); }
void goggle2_set_analog_video_active(bool on) { call("bay %d", on); }
static void analog_init(bool power, bool audio) { call("analog %d %d", power, audio); }
static void analog_tune(int to) { call("analog tune %d", to); }
rtc6715_t rtc6715 = {.init = analog_init, .set_ch = analog_tune};
void scan_core_notify_analog_powered_off(void) { call("analog is off"); }
void scan_core_notify_analog_powered_on(void) { call("analog is on"); }
void spectrum_stop(void) { call("stop sweep"); }
void Display_Osd(bool on) { call("osd recorded %d", on); }
void Source_AV(bool av_in) { call("source av %d", av_in); }
void Source_HDMI_in() { call("source hdmi"); }
void DM6302_SetChannel(uint8_t band, uint8_t channel) { call("tune %d %d", band, channel); }
void DM5680_clear_vldflg() { call("clear"); }
void DM5680_req_vldflg() { call("ask"); }
void Display_720P60_50(int mode, uint8_t is_43) { call("display 60 %d %d", mode, is_43); }
void Display_720P90(int mode) { call("display 90 %d", mode); }
void Display_1080P30(int mode) { call("display 1080 %d", mode); }
void Display_1080P24(int mode) { call("display 1080p24 %d", mode); }
void Display_HDZ(int mode, int is_43) { call("display %d %d", mode, is_43); }

int main(void) {
    freeze_time();
    tracing = false;
    setvbuf(stdout, NULL, _IOFBF, 1 << 20);
    printf("at first %d\n", g_app_state);
    g_setting = g_setting_defaults;
    for (int i = 0; i < 3000; i++) {
        g_app_state = (app_state_t[]){APP_STATE_MAINMENU, APP_STATE_SUBMENU, APP_STATE_VIDEO, APP_STATE_IMS}[next(4)];
        g_source_info.source = next(5);
        g_setting.source.hdzero_bw = next(3);
        g_setting.source.hdzero_band = next(2);
        g_setting.source.analog_channel = 1 + next(48);
        g_setting.source.analog_module = next(2);
        g_setting.source.auto_protocol_detect = next(2);
        g_setting.scan.channel = 1 + next(12) + next(2) * 0x80;
        g_setting.record.audio_source = next(3);
        g_setting.record.osd = next(2);
        g_hw_stat.hdzero_open = next(4) != 0;
        g_hw_stat.hdmiin_vtmg = next(7);
        g_hdz_detected_bw = next(2);
        user_select_index = next(10);
        camera = (camera_video_t){.mode = next(VR_1080P24 + 1), .is_43 = next(2)};
        progress_bar.start = g_bShowIMS = next(2);
        channel_osd_mode = next(200);
        defer = next(8) == 0;
        go_on = NULL;
        int what = next(8), argument = next(2);
        printf("- %d %d: state %d source %d camera %d\n", what, argument, g_app_state, g_source_info.source, camera.mode);
        switch (what) {
        case 0: app_switch_to_menu(); break;
        case 1: app_exit_menu(); break;
        case 2: app_switch_to_hdmi_in(); break;
        case 3: app_switch_to_analog(argument); break;
        case 4: hdzero_switch_channel(next(12) + argument * 0x80); break;
        case 5: app_state_push(next(20)); break;
        default: app_switch_to_hdzero(argument);
        }
        if (defer && go_on) {
            puts("the recorder has stopped");
            defer = false;
            go_on(go_on_with);
        }
        printf("= state %d source %d channel %d last %d osd %d bar %d ims %d card %d\n", g_app_state, g_source_info.source,
               g_setting.scan.channel, g_setting.autoscan.last_source, channel_osd_mode, progress_bar.start, g_bShowIMS,
               g_sdcard_det_req);
        g_sdcard_det_req = 0;
    }
    fflush(stdout);
    _exit(0);
}
