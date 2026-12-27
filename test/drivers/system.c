// Goes through the parts that talk to Linux: the clock, the ESP32's serial port,
// the framebuffer and the dial. Prints what they do. See goggles.h.
#include <errno.h>
#include <linux/input.h>
#include <minIni.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "core/app_state.h"
#include "core/common.hh"
#include "core/input_device_internal.h"
#include "core/settings.h"
#include "driver/beep.h"
#include "driver/esp32.h"
#include "driver/fbtools.h"
#include "driver/gpio.h"
#include "driver/rtc.h"
#include "goggles.h"

#define RESULT(x) printf(" -> %d", (int)(x))

// The rest of the app.
setting_t g_setting;
int btn_value, scroll_sim_mode_repeat;
bool scroll_sim_mode, scroll_sim_mode_pending;
void app_state_push(app_state_t state) { trace("app", "state %d", state); }
void roller_up(void) { trace("app", "up"); }
void roller_down(void) { trace("app", "down"); }
void btn_click(void) { trace("app", "click"); }
void btn_press(void) { trace("app", "press"); }
int ini_putl(const char *section, const char *key, long value, const char *file) {
    trace("settings", "%s.%s = %ld", section, key, value);
    return 1;
}
void esp32_handler_set_uart(uint32_t fd) { trace("esp32", "has a port: %d", fd > 0); }
bool esp32_handler_process_byte(uint8_t byte) {
    trace("esp32", "%02x", byte);
    return byte >= 0x80;
}
static atomic_int timeouts;
void esp32_handler_timeout(void) { timeouts++; }

static void show(const struct rtc_date *d) {
    trace("date", "%d-%d-%d %d:%d:%d", d->year, d->month, d->day, d->hour, d->min, d->sec);
}

static void dates(void) {
    story("dates");
    // Read the chip and set it to the same: there and back.
    for (long t = 1; t < 4200000000L; t += 12345678 + t % 1000) {
        struct rtc_date date;
        set_rtc(0, t);
        rtc_get_clock(&date);
        show(&date);
        RESULT(rtc_has_valid_date(&date));
        rtc_set_clock(&date);
    }
    set_rtc(0, -2);
    for (int year = 1896; year < 2110; year += 4)
        for (int month = 0; month < 12; month += 5)
            RESULT(rtc_days_per_month(year + month / 10, month));
    struct rtc_date odd[] = {{1969, 1, 1}, {2024, 2, 29}, {2023, 2, 29}, {2024, 13, 1}, {2024, 12, 31, 24}, {2024, 12, 31, 23, 60}, {2024, 12, 31, 23, 59, 60}, {2024, 12, 31, 23, 59, 59}, {2024, 4, 31}, {2024, 4, 0}};
    for (unsigned i = 0; i < sizeof(odd) / sizeof(*odd); i++) {
        RESULT(rtc_has_valid_date(&odd[i]));
        rtc_set_clock(&odd[i]);
    }
}

static void clocks(void) {
    static const long times[][5] = {
        {-2, -2, -2, -2, -2},                     // no clock at all
        {-2, -2, -2, -2, 1700000000},             // only /dev/rtc
        {-2, -2, -2, -2, -1},                     // which fails
        {5, 1700000000, -2, -2, 9},               // the second one has a battery
        {1700000000, 5, -1, 1800000000, -2},      // the last one is ahead
        {-1, -2, -2, -2, 1700000000},             // there, but fails
        {40, -2, -2, -2, -2},                     // starts at 1970 without power
    };
    char date[32], time[32], format[8];
    for (unsigned i = 0; i < sizeof(times) / sizeof(*times); i++) {
        struct rtc_date now;
        story("clock");
        for (int n = 0; n < 5; n++)
            set_rtc(n, times[i][n]);
        g_setting.clock.year = 2025, g_setting.clock.month = 3, g_setting.clock.day = 9 + i;
        g_setting.clock.hour = 7, g_setting.clock.min = 8, g_setting.clock.sec = 9;
        rtc_init();
        RESULT(rtc_has_battery());
        rtc_get_clock(&now);
        show(&now);
        skip_time(1000);
        for (int n = 0; n < 4; n++) {
            rtc_persist_tick();
            skip_time(n == 1 ? 100 : 299);
        }
        now.year = 2030;
        rtc_set_clock(&now);
        RESULT(rtc_has_battery());
    }
    for (int i = 0; i < 48; i++) {
        set_rtc(0, 1700000000 + i * 3601);
        g_setting.clock.format = i & 1;
        RESULT(rtc_get_clock_osd_str(date, sizeof(date), time, sizeof(time), format, sizeof(format)));
        printf(" %s %s %s", date, time, format);
    }
    RESULT(rtc_get_clock_osd_str(date, 6, time, 4, format, 2));
    printf(" %s %s %s", date, time, format);
}

static void esp32(void) {
    story("esp32");
    uint8_t bytes[200];
    for (int i = 0; i < 200; i++)
        bytes[i] = i * 7 % 113 + (i % 50 == 49 ? 0x80 : 0);
    gpio_init();
    disable_esp32();
    for (int run = 0; run < 2; run++) {
        enable_esp32();
        uart_send(3, bytes, 60);
        uart_send(3, bytes + 60, 140);
        uart_send(3, "text\nmore", 9);
        pause_ms(350);
        RESULT(timeouts > 0);
        disable_esp32();
        timeouts = 0;
    }
}

static void framebuffer(void) {
    story("framebuffer");
    FBDEV screen = {.dev = "/dev/fb0"};
    RESULT(fb_open(&screen));
    printf(" %d %d %d %d", screen.fb_var.xres, screen.fb_var.bits_per_pixel, screen.fb_mem_offset == 0, screen.fb_fix.smem_len);
    memset(screen.fb_mem, 0x5a, screen.fb_fix.smem_len);
    fb_sync(&screen);
    FBDEV missing = {.dev = "/sys/missing"};
    RESULT(fb_open(&missing));
}

static long now;
static void turn(int steps, long pause) {
    input_event(1, now, EV_REL, REL_Y, steps);
    input_event(1, now, EV_SYN, SYN_REPORT, 0);
    now += pause;
    input_read(1);
    trace("key", "%d", g_key);
    g_key = 0;
}
static void hold(int reports, long pause) {
    input_event(0, now, EV_KEY, BTN_0, 1);
    for (int i = 0; i < reports; i++) {
        input_event(0, now, EV_SYN, SYN_REPORT, 0);
        now += pause;
    }
    input_read(0);
    trace("button", "%d", btn_value);
    input_event(0, now, EV_KEY, BTN_0, 0);
    input_event(0, now, EV_SYN, SYN_REPORT, 0);
    input_read(0);
    now += pause;
    trace("key", "%d", g_key);
    g_key = 0;
}

static void dial(void) {
    static const long pauses[] = {50000, 9000, 15000, 21000, 3000};
    pthread_t thread;
    story("dial");
    now = 1000000;
    input_backend_init();
    pthread_create(&thread, NULL, input_backend_thread, NULL);
    for (int no_dial = 0; no_dial < 2; no_dial++) {
        g_setting.ease.no_dial = no_dial;
        for (int i = 0; i < 40; i++)
            turn(i / 3 % 2 ? 1 : -1, pauses[i / 8]);
        turn(3, 50000);
        input_event(2, now, EV_ABS, ABS_X, 3);
        input_event(2, now, EV_SYN, SYN_REPORT, 0);
        input_read(2);
        for (int reports = 1; reports < 70; reports += 1 + reports / 2)
            hold(reports, 10000);
        for (int repeat = SCROLL_REPEAT_NONE; repeat <= SCROLL_REPEAT_DOWN; repeat++) {
            scroll_sim_mode_repeat = repeat;
            hold(4, 10000);
            hold(14, 10000);
            scroll_sim_mode_pending = true;
            hold(12, 10000);
            RESULT(scroll_sim_mode_pending);
        }
        scroll_sim_mode_repeat = SCROLL_REPEAT_NONE;
        turn(1, 50000);
        // The clock is set back. The dial has to go on at once.
        set_wall_clock(1000);
        now = 5000;
        turn(1, 50000);
        turn(-1, 50000);
        now = 900000000;
    }
}

int main(int argc, char **argv) {
    story("before");
    dates();
    clocks();
    esp32();
    framebuffer();
    dial();
    putchar('\n');
    fflush(stdout);
    _Exit(0);
}
