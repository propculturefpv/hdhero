// Goes through everything that sets up the picture: the HDZero receivers, the
// screens and the four video sources, and prints what it does to the chips. The
// argument is the part to run.
#include <minIni.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "core/app_state.h"
#include "core/common.hh"
#include "core/dvr.h"
#include "core/input_device.h"
#include "core/msp_displayport.h"
#include "core/settings.h"
#include "driver/beep.h"
#include "driver/dm5680.h"
#include "driver/dm6302.h"
#include "driver/hardware.h"
#include "driver/i2c.h"
#include "driver/mcp3021.h"
#include "driver/screen.h"
#include "goggles.h"
#include "radio.h"

#define RESULT(x) printf(" -> %d", (int)(x))

// The rest of the app.
app_state_t g_app_state = APP_STATE_VIDEO;
source_info_t g_source_info;
setting_t g_setting;
static camera_video_t camera;
camera_video_t camera_video_snapshot(void) { return camera; }
void dvr_update_vi_conf(video_resolution_t mode) { trace("dvr", "mode %d", mode); }
void dvr_stop_live(void) { trace("dvr", "stop live"); }
void rbtn_click(right_button_t click) {}
void lqStatistics(void) {}
void recive_one_frame(uint8_t *buffer, uint8_t length) {}
int ini_putl(const char *section, const char *key, long value, const char *file) {
    trace("settings", "%s.%s = %ld", section, key, value);
    return 1;
}

static void show_status(void) {
    const hw_status_t *s = &g_hw_stat;
    trace("status", "[source %d timing %d bw %d open %d m0 %d mode %d av %d pal %d %d %d valid %d %d again %d hdmi %d %d fhd %d]\n",
          s->source_mode, s->vdpo_tmg, s->hdz_bw, s->hdzero_open, s->m0_open, s->hdz_mode, s->is_av_in, s->av_pal[0], s->av_pal[1],
          s->av_pal_w, s->av_valid[0], s->av_valid[1], s->av_reinit_req, s->hdmiin_valid, s->hdmiin_vtmg, fhd_req);
}

static void radio(void) {
    uint8_t gain[4];
    uint32_t left, right;
    for (int channel = 0; channel < BASE_CH_NUM; channel++)
        DM6302_SetChannel(0, channel);
    for (int channel = 0; channel < 8; channel++)
        DM6302_SetChannel(1, channel);

    story("start");
    for (int bw = 0; bw < 2; bw++) {
        fill_chips(3, 1);
        seed = bw * 77;
        HDZero_open(bw);
        show_status();
        HDZero_Close();
    }
    story("calibration for the wrong bands");
    fill_chips(2, 5);
    HDZero_open(0);
    show_status();
    HDZero_Close();
    story("too many bands");
    fill_chips(11, 1);
    HDZero_open(0);
    show_status();
    HDZero_Close();
    story("the left one never gets ready");
    fill_chips(1, 0);
    chips[0].busy = 1;
    HDZero_open(0);
    show_status();
    HDZero_Close();
    story("no answer");
    chips[1].silent = 1;
    HDZero_open(0);
    show_status();
    HDZero_Close();

    story("gain");
    for (seed = -200; seed < 1100; seed += 13) {
        DM6302_get_gain(gain);
        printf(" -> %d %d %d %d", gain[0], gain[1], gain[2], gain[3]);
    }
    SPI_Read(3, 0x558, &left, &right);
    printf(" %x %x", left, right);
    DM6302_Init0(2);
}

static void screens(void) {
    for (int temperature = 5; temperature < 8; temperature += 2) {
        fixed[0xad] = temperature, fixed[0xae] = 0; // Goggles 2
        screen.start_up();
        set_noise(temperature);
    }
#if defined(HDZGOGGLE)
    for (int mode = 5; mode < 8; mode += 2) {
        registers = NULL;
        set_register(0xa5, mode); // The high byte is noise.
        screen.start_up();
        registers = on_read;
    }
#endif
    for (int i = 0; i < 6; i++)
        screen.display(i / 2 & 1);
    for (int i = 0; i < 14; i++)
        screen.brightness(i);
    for (int i = 0; i < 6; i++)
        screen.pattern(i & 1, i, i * 3);
}

static void phases(void) {
    static const char inverted[] = "MODE1 3\nmode2 1\nMode3 1\n";
    clear_files();
    for (int run = 0; run < 7; run++) {
        const char *clock = NULL, *pixel = NULL, *invert = NULL;
        switch (run) {
        case 1: // Now the files are there.
            break;
        case 2:
            clock = pixel = "VIDEO_SOURCE_VERSION 0x99\r\nVIDEO_SOURCE_MENU_UI 0x12345678\r\n"; // from another version
            break;
        case 3:
            clock = pixel = "VIDEO_SOURCE_MENU_UI 0x12340000\r\nVIDEO_SOURCE_AV_IN 77\nSOMETHING 3\nVIDEO_SOURCE_HDMI_IN_720P100 010\n";
            break;
        case 4:
            clock = pixel = "VIDEO_SOURCE_AV_IN 0x01010101\nVIDEO_SOURCE_AV_IN x\nVIDEO_SOURCE_AV_IN 2\n"; // stops at the second line
            break;
        case 5:
            invert = inverted;
            break;
        case 6:
            invert = "MODE12 255\nmode11 0x2\nMODE10 1\nMODE1 0x\nMODE2 3\n";
            break;
        }
        printf("\n-- %d", run);
        if (clock)
            put_file("/etc/vclk_phase.cfg", clock);
        if (pixel)
            put_file("/etc/pclk_phase.cfg", pixel);
        if (invert)
            put_file("/mnt/extsd/vclk_phase_inv.txt", invert);
        if (run >= 3) {
            put_file("/mnt/extsd/vclk_phase_dump.cfg", "");
            put_file("/mnt/extsd/pclk_phase_dump.cfg", "");
        }
#if !defined(HDZBOXPRO)
        vclk_phase_init();
        for (int i = 0; i < VIDEO_SOURCE_NUM; i++)
            trace("phase", "%x", vclk_phase[i]);
#endif
        pclk_phase_init();
        show_file("/etc/vclk_phase.cfg");
        show_file("/etc/pclk_phase.cfg");
        show_file("/mnt/extsd/vclk_phase_dump.cfg");
        show_file("/mnt/extsd/pclk_phase_dump.cfg");
        Display_UI(); // uses them
    }
    clear_files();
#if !defined(HDZBOXPRO)
    vclk_phase_init();
#endif
    pclk_phase_init();
}

static void menu(void) {
    story("menu");
    Display_UI_init();
#if !defined(HDZBOXPRO)
    screen_vtmg_invalidate();
#endif
    Display_UI();
    for (int fps = 25; fps <= 120; fps += 5) {
        RESULT(Display_Playback(fps));
        show_status();
    }
    Display_UI();
    Display_Osd(true);
    Display_Osd(false);
    fixed[0x84] = 0x11;
    RESULT(Display_Osd_Readback());
    for (int i = 0; i < 256; i += 5) {
        Set_Brightness(i);
        Set_Contrast(i);
        Set_Saturation(i);
        Set_HT_status(i & 1, i, i);
        Set_HT_dat(i * 257, i * 91, 65535 - i);
    }
    for (int i = 0x40; i < 0x100; i++) {
        fixed[0x18] = i, fixed[0x19] = i & 1 ? 0x1c : 0;
        RESULT(Get_HAN_status());
    }
    for (int source = SOURCE_MODE_UI; source <= SOURCE_MODE_HDMIIN; source++)
        for (fixed[0x11] = 0; fixed[0x11] < 6; fixed[0x11]++) {
            g_hw_stat.source_mode = source;
            RESULT(Get_VideoLatancy_status());
        }

    story("power of the analog module");
    for (int i = 0; i < 1 << 7; i++) {
        g_setting.source.analog_module = i & 1 ? SETTING_SOURCES_ANALOG_MODULE_EXTERNAL : SETTING_SOURCES_ANALOG_MODULE_INTERNAL;
        g_setting.source.auto_protocol_detect = i >> 1 & 1;
        g_setting.power.power_ana = i >> 2 & 1;
        g_source_info.source = i >> 3 & 1 ? SOURCE_AV_MODULE : SOURCE_HDZERO;
        g_app_state = i >> 4 & 1 ? APP_STATE_SLEEP : APP_STATE_VIDEO;
#if defined(HDZGOGGLE2)
        goggle2_set_analog_video_active(i >> 5 & 1);
#endif
        Analog_Module_Power(i % 5 == 0);
        printf(" -> %d", i);
    }
}

static void hdzero(void) {
    story("hdzero");
    HDZero_open(0);
    show_status();
    HDZero_open(0);
    HDZero_open(1);
    show_status();
    for (int mode = VR_720P50; mode <= VR_1080P24; mode++)
        for (int is_43 = 0; is_43 < 2; is_43++) {
#if defined(HDZBOXPRO)
            Display_HDZ(mode, is_43);
#else
            Display_720P60_50(mode, is_43);
            Display_720P90(mode);
            Display_1080P30(mode);
            Display_1080P24(mode);
#endif
            show_status();
        }
    // Every change from one camera mode to another.
    for (int i = 0; i < 200; i++) {
        camera.mode = i * 7 % 11 * (i % 3 != 2) + i % 3;
        if (camera.mode > VR_1080P60)
            camera.mode = VR_720P60;
        camera.is_43 = i / 5 & 1;
        RESULT(HDZERO_detect());
        show_status();
        RESULT(HDZERO_detect());
    }
    HDZero_Close();
    show_status();
    // Without an answer from the receivers.
    chips[0].silent = 1;
    HDZero_open(1);
    show_status();
    HDZero_Close();
}

static int decoder_status;
static int av_registers(int port, int device, int reg) {
    if (port == 2 && device == ADDR_TP2825)
        return reg == 0x01 ? decoder_status : 0;
    return on_read(port, device, reg);
}
static void analog(void) {
    story("analog");
    registers = av_registers;
    for (int run = 0; run < 16; run++) {
        g_setting.source.analog_format = run & 1;
        g_setting.source.analog_ratio = run >> 1 & 1;
        g_setting.source.analog_auto = run >> 2 & 1;
        g_setting.osd.orbit = run % 3;
        printf("\n-- %d", run);
        if (run & 8)
            Display_UI();
        else
            Source_AV(run & 2);
#if defined(HDZGOGGLE)
        Source_AV_retime();
#endif
        show_status();
        srand(run);
        for (int i = 0; i < 60; i++) {
            // Stay in a state for a while, mostly in one that means something.
            static const int states[] = {0x80, 0x2c, 0x28, 0x68, 0x69, 0x48, 0x49, 0x60, 0x0c, 0x08, 0x00, 0x7b};
            const int status = rand() % 4 ? states[rand() % 12] : rand() % 256;
            for (int n = rand() % 3 ? 1 : 14; n; n--) {
                decoder_status = status;
                RESULT(AV_in_detect());
            }
            show_status();
        }
    }
    registers = on_read;
}

static int hdmi_present, hdmi_clock, hdmi_code, hdmi_size, hdmi_color;
static int hdmi_registers(int port, int device, int reg) {
    static const int width[] = {1920, 1280, 640}, height[] = {1080, 720, 480}, line[] = {2200, 1650, 800}, lines[] = {1125, 750, 525};
    if (port != 3 || device != ADDR_IT66021)
        return on_read(port, device, reg);
    switch (reg) {
    case 0x99: return hdmi_present << 3;
    case 0x9a: return hdmi_clock;
    case 0x9c: return line[hdmi_size] & 0xff;
    case 0x9d: return line[hdmi_size] >> 8;
    case 0x9e: return width[hdmi_size] & 0xff;
    case 0x9f: return width[hdmi_size] >> 8;
    case 0xa3: return lines[hdmi_size] & 0xff;
    case 0xa4: return lines[hdmi_size] >> 8 | height[hdmi_size] >> 8 << 4;
    case 0xa5: return height[hdmi_size] & 0xff;
    case 0x15: return hdmi_color << 5;
    case 0x18: return hdmi_code;
    }
    return 0;
}
static void hdmi(void) {
    story("hdmi");
    registers = hdmi_registers;
    g_setting.record.osd = true;
    for (int run = 0; run < 3; run++) {
        if (run == 1)
            Display_UI();
        else
            Source_HDMI_in();
        show_status();
        srand(run);
        for (int i = 0; i < 40; i++) {
            hdmi_present = rand() % 5 != 0;
            hdmi_clock = 20 + rand() % 90;
            hdmi_code = rand() % 2 ? 0 : 16 + rand() % 2 * 3;
            hdmi_size = rand() % 3;
            hdmi_color = rand() % 3;
            for (int n = hdmi_present || i % 4 ? 2 : 65; n; n--)
                RESULT(HDMI_in_detect());
            show_status();
        }
    }
    g_hw_stat.source_mode = SOURCE_MODE_HDZERO;
    RESULT(HDMI_in_detect());
    registers = on_read;
}

int main(int argc, char **argv) {
    static void (*const parts[])(void) = {radio, screens, phases, menu, hdzero, analog, hdmi};
    const int part = argc > 1 ? atoi(argv[1]) : 0;
    story("before");
    written = on_write;
    registers = on_read;
    set_noise(1);
    iic_init();
    uart_init();
    fixed[0x12] = part & 1; // the revision of the goggles
    mcp3021_init();
    fill_chips(3, 1);
    hw_stat_init();
    show_status();
    parts[part]();
    show_status();
    putchar('\n');
}
