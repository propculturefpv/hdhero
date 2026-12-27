// Calls every driver function and prints what reaches the hardware. The expected
// output in expected/ was recorded from the C drivers before they became Rust.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "core/app_state.h"
#include "core/common.hh"
#include "core/settings.h"
#include "core/input_device.h"
#include "core/msp_displayport.h"
#include "driver/beep.h"
#include "driver/dm5680.h"
#include "driver/fans.h"
#include "driver/gpadc.h"
#include "driver/gpio.h"
#include "driver/hardware.h"
#include "driver/i2c.h"
#include "driver/it66021.h"
#include "driver/it66121.h"
#include "driver/mcp3021.h"
#include "driver/nct75.h"
#include "driver/rtc6715.h"
#include "driver/tp2825.h"
#include "driver/uart.h"
#include "goggles.h"

#define RESULT(call) printf(" -> %d", (int)(call))

static void buses(void) {
    story("i2c");
    uint8_t data[4] = {1, 2, 3, 4};
    RESULT(i2c_write(1, 0x68, 5, 6));
    RESULT(i2c_write(4, 0x68, 5, 6));
    RESULT(i2c_write(-1, 0x68, 5, 6));
    RESULT(i2c_read(3, 0x49, 7));
    RESULT(i2c_read(9, 0x49, 7));
    RESULT(i2c_write_n(1, 0x68, 8, data, 4));
    RESULT(i2c_write_n(5, 0x68, 8, data, 4));
    RESULT(i2c_read_n(1, 0x68, 9, data, 4));
    RESULT(i2c_read_n(5, 0x68, 9, data, 4));
    printf(" %d %d %d %d", data[0], data[1], data[2], data[3]);

    story("uart");
    int fd = uart_open(2);
    RESULT(uart_write_byte(fd, 0x55));
    RESULT(uart_write(fd, data, 3));
    static const int speeds[] = {2400, 4800, 9600, 115200, 230400, 460800, 7};
    for (int i = 0; i < 7; i++)
        RESULT(uart_set_opt(fd, speeds[i], i & 1 ? 7 : 8, "NEO"[i % 3], 1 + (i & 1)));
    uart_close(fd);

    story("gpio");
    gpio_init();
    gpio_open(7);
    gpio_set(7, true);
    gpio_set(7, false);
}

static void analog(void) {
    story("gpadc");
    gpadc_init();
    gpadc_on(1);
    gpadc_on(0);
    static const char *const answers[] = {NULL, "read 0x05070080:0x123", "read 0x05070084:0x123", "broken", "read 0x5070080:0xfff"};
    for (int i = 0; i < 5; i++) {
        set_file(ADC0_FILE, answers[i]);
        RESULT(gpdac0_get());
        RESULT(gpdac0_get_fast());
#if defined(HDZGOGGLE2) || defined(HDZBOXPRO)
        RESULT(rtc6715_get_rssi());
#endif
    }

    story("rtc6715");
    for (int i = 0; i < 4; i++)
        rtc6715.init(i & 1, i & 2);
    for (int i = 0; i < 48; i++)
        rtc6715.set_ch(i);
#if defined(HDZGOGGLE2) || defined(HDZBOXPRO)
    rtc6715_tune_prepare();
    for (int mhz = 5325; mhz <= 5945; mhz += 7) {
        rtc6715_tune_fast(mhz, mhz);
        RESULT(rtc6715_freq_to_reg(mhz));
    }
#endif

    story("tp2825");
    static const int chips[] = {4, 0};
    for (int i = 0; i < 8; i++) {
        set_register(0x24, chips[i / 4]);
        vclk_phase[VIDEO_SOURCE_TP2825_EX] = i & 1;
        TP2825_init(i & 1, i & 2);
        RESULT(g_hw_stat.IS_TP2825_L);
        TP2825_Switch_Mode(i & 1);
        TP2825_Switch_CH(i & 1);
        TP2825_Set_Pclk(i & 1);
        for (int clamp = 0; clamp < 3; clamp++) {
            TP2825_Set_Clamp(clamp);
            TP2825_Set_Clamp(clamp);
        }
#if defined(HDZBOXPRO)
        for (int n = 0; n < 24; n++)
            TP2825_orbit(n / 10);
#endif
    }
    TP2825_close();
}

static void hdmi(void) {
    story("it66121");
    IT66121_init();
    for (int id = 0; id < 3; id++) {
        set_register(0x02, id * 0x10 + 2);
        for (int i = 0; i < 8; i++)
            IT66121_set_phase(i & 3, i >> 2);
    }
    IT66121_close();

    story("it66021");
    set_noise(3);
    IT66021_init();
    IT66021_Set_CSMatrix(0);
    IT66021_Set_CSMatrix(1);
    IT66021_Set_Pclk(0, 0);
    IT66021_Set_Pclk(1, 3);
    for (int i = 0; i < 40; i++) {
        set_noise(i * 77);
        RESULT(IT66021_Sig_det());
        RESULT(IT66021_Get_CS());
    }
    IT66021_close();
}

// A picture of the given size and rate, as the HDMI receiver measures it.
static struct {
    int width, height, line, lines, clock, vic;
} signal;
static int signal_registers(int port, int device, int reg) {
    if (port != 3 || device != ADDR_IT66021)
        return -1;
    switch (reg) {
    case 0x9a: return signal.clock;
    case 0x9c: return signal.line & 0xff;
    case 0x9d: return signal.line >> 8;
    case 0x9e: return signal.width & 0xff;
    case 0x9f: return signal.width >> 8;
    case 0xa3: return signal.lines & 0xff;
    case 0xa4: return signal.lines >> 8 | (signal.height >> 8) << 4;
    case 0xa5: return signal.height & 0xff;
    case 0x18: return signal.vic;
    }
    return -1;
}

static void timing(void) {
    story("hdmi timing");
    registers = signal_registers;
    static const int sizes[][4] = {{1920, 1080, 2200, 1125}, {1920, 1080, 2640, 1125}, {1280, 720, 1650, 750}, {1280, 720, 1980, 750}, {640, 480, 800, 525}, {1920, 1080, 0, 0}};
    static const int vics[] = {0, 4, 16, 19, 31};
    for (int size = 0; size < 6; size++)
        for (int clock = 0; clock < 256; clock += 5)
            for (int vic = 0; vic < (clock % 25 ? 1 : 5); vic++) {
                signal.width = sizes[size][0], signal.height = sizes[size][1];
                signal.line = sizes[size][2], signal.lines = sizes[size][3];
                signal.clock = clock, signal.vic = vics[vic];
                int reference = 0, mode = IT66021_Get_VTMG(&reference);
                printf("%s%d/%d", clock || vic ? " " : "\n", mode, reference);
            }
    registers = NULL;
}

// Everything the receivers' UARTs lead to, in the rest of the app.
hw_status_t g_hw_stat;
uint32_t vclk_phase[VIDEO_SOURCE_NUM];
atomic_int g_key;
app_state_t g_app_state = APP_STATE_VIDEO;
source_info_t g_source_info;
setting_t g_setting;
void rbtn_click(right_button_t click) { trace("app", "button %d", click); }
void lqStatistics(void) { trace("app", "lq"); }
void recive_one_frame(uint8_t *buffer, uint8_t length) {
    trace("app", "frame");
    for (int i = 0; i < length; i++)
        trace("app", "%02x", buffer[i]);
    putchar('\n');
}

static void show_receivers(void) {
    pause_ms(20);
    for (int i = 0; i < 2; i++) {
        const rx_status_t *r = &rx_status[i];
        trace("receiver", "[%d ver %d valid %d rssi %d %d dlq %d stat %d vtx %d %d %d reg %d]", i, r->rx_ver, r->rx_valid,
              r->rx_rssi[0], r->rx_rssi[1], r->rx_DLQ, r->rx_Stat, r->rx_vtx_type, r->rx_vtx_ver, r->rx_vtx_stat, r->rx_regval);
    }
    trace("receiver", "key %d", g_key);
}

static void packet(int port, uint8_t command, const char *data, int length) {
    uint8_t bytes[80] = {0xcc, 0x33, length + 1, command};
    memcpy(bytes + 4, data, length);
    uart_send(port, bytes, length + 4);
    show_receivers();
}

static void receivers(void) {
    story("receiver commands");
    uart_init();
    uart_init();
    DM5680_req_ver();
    DM5680_ResetRF(1);
    DM5680_ResetRF(0);
    DM5680_ResetHDMI_TX(1);
    DM5680_ResetHDMI_RX(1);
    DM5680_ExternalAnalog_Power(1);
    DM5680_ExternalAnalog_Power(0);
    DM5680_SetBB(1);
    DM5680_SetFPS(9);
    DM5680_req_rssi();
    DM5680_WriteReg(1, 2, 3);
    DM5680_ReadReg(4, 5);
    DM5680_SetBR(1);
    DM5680_req_vldflg();

    story("receiver answers");
    for (int port = 1; port <= 2; port++) {
        packet(port, 0x01, "\x07", 1);
        packet(port, 0x11, "\x01", 1);
        packet(port, 0x19, "\x42", 1);
        packet(port, 0x14, "\x01\x02\x03\x06", 4);
        packet(port, 0x14, "\x04\x05\x06\x06", 4); // wrong checksum
        for (int i = 0; i < 24; i++) {
            char rssi[5] = {40 + i * 7 % 11, 60 - i * 5 % 13, i % 9, 1};
            rssi[4] = rssi[0] + rssi[1] + rssi[2] + rssi[3];
            packet(port, 0x12, rssi, 5);
        }
        packet(port, 0x15, "abcdefghij\x99", 11);
        packet(port, 0x77, "??", 2);
    }
    g_app_state = APP_STATE_MAINMENU;
    packet(2, 0x15, "abcdefghij\x99", 11);
    // In pieces, with noise before and between, and two in one go.
    uart_send(2, "\xcc\x00\xcc", 3);
    uart_send(2, "\x33\x02", 2);
    uart_send(2, "\x01\x09\xcc\x33\x02\x11", 6);
    show_receivers();
    uart_send(2, "\x05zz\xcc\x33\x02\x01\x0a\xcc\x33\x02\x19\x0b", 13);
    show_receivers();
    DM5680_clear_vldflg();
    show_receivers();

    story("right button");
    packet(1, 0x20, "\x01", 1); // long
    packet(1, 0x20, "\x00", 1); // two short ones
    packet(1, 0x20, "\x00", 1);
    packet(1, 0x20, "\x00", 1); // one short one
    pause_ms(400);
    packet(2, 0x20, "\x00", 1); // the wrong side
    pause_ms(400);
    show_receivers();
}

static int zero_voltage(int port, int device, int reg) { return port == 2 && device == ADDR_FPGA && (reg == 0x12 || reg == 0x13) ? 0 : -1; }

static void sensors(void) {
    story("fans");
    for (int i = 0; i < 7; i++) {
        fans_top_setspeed(i);
        fans_left_setspeed(i);
        fans_right_setspeed(i);
        printf(" (%d %d %d)", fan_speed.top, fan_speed.left, fan_speed.right);
    }

    story("before the revision is known");
    set_file("/sys/bus/iio/devices/iio:device0/in_voltage0_raw", "3712\n");
    set_file("/sys/bus/iio/devices/iio:device1/in_voltage0_raw", "41\n");
    set_file("/sys/bus/iio/devices/iio:device2/in_voltage0_raw", "junk\n");
    RESULT(nct_read_temperature(NCT_TOP));
}

static void revision(bool first) {
    for (int i = 0; i < 3; i++) {
        RESULT(read_voltage());
        RESULT(getHwRevision());
    }
    for (int i = 0; i < 3; i++)
        RESULT(nct_read_temperature(i));
    if (first) {
        set_file("/sys/bus/iio/devices/iio:device0/in_voltage0_raw", NULL);
        RESULT(read_voltage());
    }
}

int main(int argc, char **argv) {
    (void)argc;
    iic_init();
    uart_init();
    const int first = atoi(argv[1]);
    sensors();
    if (first) {
        story("first revision");
        registers = zero_voltage;
        revision(true);
        return 0;
    }
    receivers();
    story("second revision");
    revision(false);
    buses();
    analog();
    hdmi();
    timing();
    putchar('\n');
}
