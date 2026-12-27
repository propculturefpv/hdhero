#include <assert.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "core/msp_displayport.h"
#include "driver/hardware.h"
#include "driver/screen.h"
#include "driver/rtc6715.h"
#include "core/app_state.h"
#include "core/common.hh"
#include "core/settings.h"
#include "ui/ui_main_menu.h"
#include "driver/beep.h"
#include "driver/gpio.h"
#include "driver/i2c.h"
#include "driver/mcp3021.h"
#include "driver/dm5680.h"
#include "core/input_device.h"
#include "../drivers/goggles.h"
#include "../drivers/radio.h"

static int inject_at;
static int fps_calls;
static int recorded_format;
static bool late_retime;
static bool check_readback;
static int channel_tunes;
static bool baseband_on;
setting_t g_setting;
source_info_t g_source_info;
progress_bar_t progress_bar;
int valid_channel_tb[10], user_select_index;

#if defined(HDZGOGGLE2)
static int bay_power = -1, bay_beeps;

static void on_pin(int number, bool high) {
    if (number == GPIO_BEEP && high)
        bay_beeps++;
}

// The beeper has a thread of its own. Let it finish, or it misses the next one.
static int beeps(void) {
    pause_ms(50);
    return bay_beeps;
}

static void test_expansion_power(void) {
    g_setting.source.analog_module = SETTING_SOURCES_ANALOG_MODULE_EXTERNAL;
    g_setting.power.power_ana = true;
    g_source_info.source = SOURCE_AV_MODULE; // The menu remembers Analog.
    Analog_Module_Power(true);
    assert(bay_power == 0 && beeps() == 0);
    goggle2_set_analog_video_active(true);
    assert(bay_power == 1 && beeps() == 1);
    goggle2_set_analog_video_active(false);
    assert(bay_power == 0 && beeps() == 2);

    g_setting.power.power_ana = false;
    Analog_Module_Power(true);
    goggle2_set_analog_video_active(true);
    goggle2_set_analog_video_active(false);
    assert(bay_power == 1 && beeps() == 3);
    g_setting.source.auto_protocol_detect = true;
    Analog_Module_Power(false);
    assert(bay_power == 0 && beeps() == 4);
}
#endif

static void publish(uint8_t mode, uint8_t ratio) {
    uint8_t packet[18] = {HEADER0, HEADER1, 0xff, 12, mode, 'B', 'T', 'F', 'L'};
    packet[15] = ratio ? 0xaa : 0x55;
    for (int i = 0; i < 16; i++) { // The two checksums.
        packet[16] ^= packet[i];
        packet[17] ^= packet[i];
        for (int bit = 0; bit < 8; bit++)
            packet[17] = packet[17] & 0x80 ? packet[17] << 1 ^ 0xd5 : packet[17] << 1;
    }
    recive_one_frame(packet, sizeof(packet));
    recive_one_frame(packet, sizeof(packet)); // the existing camera-type debounce needs two packets
}

static void inject(int point) {
    if (inject_at == point) {
        inject_at = 0;
        publish(0x77, 0); // another packet arrives while the switch is blocked
    }
}

static void on_command(int port, int command, int value) {
    if (port != 2) // Both get most of them. Count one.
        return;
    switch (command) {
    case 0x06:
#if defined(HDZGOGGLE2)
        bay_power = value;
#endif
        break;
    case 0x10:
        baseband_on = value;
        break;
    case 0x17: // The camera mode.
        fps_calls++;
        inject(1);
        break;
    }
}
// Called while the source changes, so the lock for that is held.
void dvr_update_vi_conf(video_resolution_t mode) {
    recorded_format = mode;
    if (check_readback) {
        check_readback = false;
        alarm(5); // Readback must not wait on the mode-change lock.
        assert(Display_Osd_Readback() == 0x11);
        alarm(0);
    }
    inject(2);
}
void dvr_stop_live(void) { inject(3); }
bool dvr_defer_transition(void (*resume)(uintptr_t), uintptr_t argument) { return false; }
// The linker puts this in place of the call in app_state.c.
void __real_Display_Osd(bool on);
void __wrap_Display_Osd(bool on) {
    __real_Display_Osd(on);
    if (late_retime) {
        late_retime = false;
        publish(0x77, 0);
        assert(HDZERO_detect() == 1);
    }
}
void load_fc_osd_font(uint8_t fhd) {}
static void analog_init(bool power, bool audio) {}
rtc6715_t rtc6715 = {.init = analog_init};
uint8_t hdzero_effective_bw(void) { return 0; }
static int sweep_stops;
void spectrum_stop(void) { sweep_stops++; }
void scan_core_notify_analog_powered_off(void) {}
void DM6302_SetChannel(uint8_t band, uint8_t channel) { channel_tunes++; }
void osd_detecting_show(bool on) {}
void osd_fhd(uint8_t fhd) {}
int osd_clear(void) { return 0; }
void osd_show(bool on) {}
void osd_signal_update(void) {}
void rbtn_click(right_button_t click) {}
uint8_t channel_osd_mode;
uint32_t lv_timer_handler(void) { return 0; }
int lvgl_switch_to_720p(void) { return 0; }
int lvgl_switch_to_1080p(void) { return 0; }
void image_settings_apply(setting_image_source_t source) {}
int ini_putl(const char *section, const char *key, long value, const char *path) { return 1; }

int main(void) {
    tracing = false;
    written = on_write;
    registers = on_read;
    commanded = on_command;
    fixed[0x84] = 0x11; // The OSD is on.
#if defined(HDZGOGGLE2)
    fixed[0x12] = 1; // The second revision. It can switch the bay.
#endif
    iic_init();
    uart_init();
    mcp3021_init();
    fill_chips(3, 1);
#if defined(HDZGOGGLE2)
    pin = on_pin;
    beep_init();
    pause_ms(50);
#endif
#if defined(HDZBOXPRO) || defined(HDZGOGGLE2)
    // The radio can switch to video from the Spectrum page.
    sweep_stops = 0;
    app_switch_to_hdzero(true);
    assert(sweep_stops == 1);
#endif
    hw_stat_init();
    check_readback = true;
    for (int point = 1; point <= 3; point++) {
        g_hw_stat.source_mode = SOURCE_MODE_HDZERO;
        g_hw_stat.hdz_mode = VR_720P60;
        publish(0x33, 1); // 540p60
        camera_video_t before = camera_video_snapshot();
        assert(before.mode == VR_540P60 && before.is_43 == 1);
        fps_calls = 0;
        inject_at = point;
        assert(HDZERO_detect() == 1);
        assert(g_hw_stat.hdz_mode == VR_540P60);
        assert(recorded_format == VR_540P60);
        assert(CAM_MODE == VR_1080P30);
        assert(HDZERO_detect() == 1);
        assert(g_hw_stat.hdz_mode == VR_1080P30);
        assert(recorded_format == VR_1080P30);
        assert(HDZERO_detect() == 0);
        assert(fps_calls == 2);
        assert(!check_readback);
    }

    // Direct source entry must update the same applied-mode cache as polling.
    publish(0xaa, 0);
#if defined(HDZBOXPRO)
    Display_HDZ(VR_540P60, 0);
#else
    Display_720P60_50(VR_540P60, 0);
#endif
    assert(g_hw_stat.hdz_mode == VR_540P60);
    assert(HDZERO_detect() == 1);
    assert(g_hw_stat.hdz_mode == VR_720P60);
    assert(recorded_format == VR_720P60);
    // A background retime after source entry's display lock is released must
    // not be undone by the main thread's later DVR tail.
    publish(0x33, 0);
    g_setting.scan.channel = 1;
    g_hw_stat.hdzero_open = 1;
    late_retime = true;
    app_switch_to_hdzero(true);
    assert(!late_retime);
    assert(g_hw_stat.hdz_mode == VR_1080P30);
    assert(recorded_format == VR_1080P30);
#if defined(HDZGOGGLE)
    HDZero_Close();
    channel_tunes = 0;
    chips[1].silent = 1;
    app_switch_to_hdzero(true);
    assert(!g_hw_stat.hdzero_open && !baseband_on && channel_tunes == 0);
    chips[1].silent = 0;
    app_switch_to_hdzero(true);
    assert(g_hw_stat.hdzero_open && baseband_on && channel_tunes == 1);
#endif
#if defined(HDZGOGGLE2)
    test_expansion_power();
#endif
    puts("camera mode: OSD readback, in-flight updates and direct-entry cache passed");
}
