// The HDMI input, seen from the registers of its receiver.
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "../drivers/goggles.h"
#include "core/app_state.h"
#include "core/common.hh"
#include "core/dvr.h"
#include "core/input_device.h"
#include "core/msp_displayport.h"
#include "core/settings.h"
#include "driver/dm5680.h"
#include "driver/hardware.h"
#include "driver/i2c.h"

static int signal_present;
static int detected_timing = HDMIIN_VTMG_720P60;
static int receiver_resets;
static int signal_reads;
static int timing_reads;
static int display_enabled;
static int configured_vi = -1;
static int receiver_phase = -1;

// The rest of the app.
setting_t g_setting;
source_info_t g_source_info;
app_state_t g_app_state;
camera_video_t camera_video_snapshot(void) { return (camera_video_t){0}; }
void dvr_stop_live(void) {}
void rbtn_click(right_button_t click) {}
void lqStatistics(void) {}
void recive_one_frame(uint8_t *buffer, uint8_t length) {}
int ini_putl(const char *section, const char *key, long value, const char *path) { return 1; }

void dvr_update_vi_conf(video_resolution_t fmt) {
    configured_vi = fmt;
}

static int on_read(int port, int device, int reg) {
    if (port != 3 || device != ADDR_IT66021)
        return 0;
    const bool known = detected_timing == HDMIIN_VTMG_720P60;
    const int width = known ? 1280 : 640, height = known ? 720 : 480;
    switch (reg) {
    case 0x99:
        signal_reads++;
        return signal_present << 3;
    case 0x9a: // The pixel clock.
        return 92;
    case 0x9e:
        timing_reads++;
        return width & 0xff;
    case 0x9f:
        return width >> 8;
    case 0xa4:
        return height >> 8 << 4;
    case 0xa5:
        return height & 0xff;
    case 0x18: // 720p60
        return 4;
    }
    return 0;
}

static void on_write(int port, int device, int reg, int value) {
    if (port == 3 && device == ADDR_IT66021 && reg == 0x50)
        receiver_phase = value;
#if defined(HDZGOGGLE)
    const bool screen = port == 2 && device == ADDR_AL && reg == 0x13;
    const int on = 0x03, off = 0x80;
#elif defined(HDZGOGGLE2)
    const bool screen = port == 2 && device == ADDR_FPGA && reg == 0xa3;
    const int on = 0x03, off = 0x80;
#else
    const bool screen = port == 2 && device == ADDR_FPGA && reg == 0x8b;
    const int on = 0xfe, off = 0x81;
#endif
    if (screen && (value == on || value == off))
        display_enabled = value == on;
}

static void on_command(int port, int command, int value) {
    if (port == 2 && command == 0x05 && value == 0)
        receiver_resets++;
}

static void ticks(int count) {
    for (int i = 0; i < count; i++)
        HDMI_in_detect();
}

static void test_retry(source_mode_t source) {
    g_hw_stat.source_mode = source;
    ticks(19);
    assert(receiver_resets == 0);
    ticks(1);
    assert(receiver_resets == 1);
    ticks(39);
    assert(receiver_resets == 1);
    ticks(1);
    assert(receiver_resets == 2);
    ticks(40);
    assert(receiver_resets == 3);
    assert(signal_reads == 100);
    assert(timing_reads == 0);
}

static void test_other_sources(void) {
    g_hw_stat.source_mode = SOURCE_MODE_HDZERO;
    ticks(100);
    g_hw_stat.source_mode = SOURCE_MODE_AV;
    ticks(100);
    assert(receiver_resets == 0);
    assert(signal_reads == 0);
}

static void test_transient_loss(void) {
    g_hw_stat.source_mode = SOURCE_MODE_UI;
    ticks(19);
    signal_present = 1;
    ticks(1);
    signal_present = 0;
    ticks(19);
    assert(receiver_resets == 0);
    ticks(1);
    assert(receiver_resets == 1);
}

static void test_recovery(void) {
    g_hw_stat.source_mode = SOURCE_MODE_HDMIIN;
    clear_files(); // Then these take the default phases.
    pclk_phase_init();
#if defined(HDZGOGGLE2)
    vclk_phase_init();
#endif
    ticks(20);
    assert(receiver_resets == 1);
    signal_present = 1;
    ticks(1);
    assert(g_hw_stat.hdmiin_valid == 1);
    assert(g_hw_stat.hdmiin_vtmg == HDMIIN_VTMG_720P60);
    assert(configured_vi == VR_720P60);
    assert(display_enabled == 1);
#if defined(HDZGOGGLE2)
    assert(receiver_phase == 0xa1);
#else
    assert(receiver_phase == 0xb0); // Not inverted.
#endif
    ticks(100);
    assert(receiver_resets == 1);
    signal_present = 0;
    ticks(19);
    assert(receiver_resets == 1);
    ticks(1);
    assert(receiver_resets == 2);
    signal_present = 1;
    configured_vi = -1;
    receiver_phase = -1;
    display_enabled = 0;
    ticks(1);
    assert(configured_vi == VR_720P60);
    assert(display_enabled == 1);
    assert(receiver_phase != -1);
}

static void test_present_unknown(void) {
    g_hw_stat.source_mode = SOURCE_MODE_HDMIIN;
    signal_present = 1;
    detected_timing = HDMIIN_VTMG_UNKNOW;
    ticks(100);
    assert(receiver_resets == 0);
    assert(g_hw_stat.hdmiin_valid == 1);
    assert(timing_reads == 100);
    assert(display_enabled == 0);
    assert(configured_vi == -1);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    tracing = false;
    registers = on_read;
    written = on_write;
    commanded = on_command;
    iic_init();
    uart_init();
    if (strcmp(argv[1], "retry-ui") == 0)
        test_retry(SOURCE_MODE_UI);
    else if (strcmp(argv[1], "retry-hdmi") == 0)
        test_retry(SOURCE_MODE_HDMIIN);
    else if (strcmp(argv[1], "other-sources") == 0)
        test_other_sources();
    else if (strcmp(argv[1], "transient-loss") == 0)
        test_transient_loss();
    else if (strcmp(argv[1], "recovery") == 0)
        test_recovery();
    else if (strcmp(argv[1], "present-unknown") == 0)
        test_present_unknown();
    else
        assert(!"Unknown test scenario");
    printf("HDMI reacquire: %s passed\n", argv[1]);
    return 0;
}
