// A long conversation with the ExpressLRS backpack: channel changes, recording,
// OSD, damaged packets. Prints what the app does and answers. expected/ was
// recorded from elrs.c.
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "../drivers/goggles.h"
#include "core/app_state.h"
#include "core/battery.h"
#include "core/common.hh"
#include "core/dvr.h"
#include "core/elrs.h"
#include "core/osd.h"
#include "core/settings.h"
#include "driver/dm5680.h"
#include "driver/esp32.h"
#include "driver/gpio.h"
#include "driver/hardware.h"
#include "driver/i2c.h"
#include "ui/page_version.h"
#include "ui/ui_main_menu.h"

// The rest of the app.
app_state_t g_app_state;
source_info_t g_source_info;
atomic_int g_init_done;
pthread_mutex_t lvgl_mutex = PTHREAD_MUTEX_INITIALIZER;
dvr_atomic_bool dvr_is_recording, record_pending;
uint8_t channel_osd_sent;
static bool defer;
static void (*go_on)(uintptr_t);
static uintptr_t go_on_with;
void app_state_push(app_state_t state) { printf("state %d\n", g_app_state = state); }
void app_switch_to_hdzero(bool is_default) { printf("to HDZero band %d channel %d\n", g_setting.source.hdzero_band, g_setting.scan.channel); }
void app_switch_to_analog(bool av_in) { printf("to analog %d channel %d\n", av_in, g_setting.source.analog_channel); }
void dvr_cmd(osd_dvr_cmd_t command) { printf("dvr %d\n", command); }
void dvr_select_audio_source(uint8_t source) { printf("audio %d\n", source); }
void dvr_enable_line_out(bool on) { printf("line out %d\n", on); }
void dvr_set_race_label(const uint8_t *label, uint16_t length) { printf("label '%.*s'\n", length, label); }
bool dvr_defer_transition(void (*resume)(uintptr_t), uintptr_t argument) {
    go_on = resume;
    go_on_with = argument;
    return defer;
}
void osd_signal_update(void) { puts("draw"); }
int generate_current_version(sys_version_t *version) {
    version->app_major = 1, version->app_minor = 2, version->app_patch = 3;
    return 0;
}
int ini_putl(const char *section, const char *key, long value, const char *file) {
    return printf("save %s %s %ld\n", section, key, value);
}
static lv_timer_t timer;
lv_timer_t *lv_timer_create(lv_timer_cb_t function, uint32_t period, void *data) {
    printf("timer %d\n", period);
    timer.timer_cb = function;
    return &timer;
}
void lv_timer_del(lv_timer_t *which) { puts("timer ends"); }

static unsigned state = 1;
static unsigned next(unsigned below) {
    state = state * 1103515245 + 12345;
    return (state >> 16) % below;
}

static int answers;
static void show_answers(void) {
    uint8_t data[200];
    for (ssize_t n; (n = read(answers, data, sizeof(data))) > 0;) {
        printf("sent");
        for (ssize_t i = 0; i < n; i++) printf(" %02x", data[i]);
        putchar('\n');
    }
}

static void bytes(const uint8_t *data, int length) {
    int unused = 0;
    for (int i = 0; i < length; i++) unused += !esp32_handler_process_byte(data[i]);
    if (unused) printf("text %d\n", unused);
}

static void packet(char type, int function, const uint8_t *payload, int size) {
    uint8_t data[80] = {'$', 'X', type, 0, function, function >> 8, size, 0}, crc = 0;
    memcpy(data + 8, payload, size);
    for (int i = 3; i < size + 8; i++) {
        crc ^= data[i];
        for (int bit = 0; bit < 8; bit++) crc = crc & 0x80 ? crc << 1 ^ 0xd5 : crc << 1;
    }
    data[size + 8] = crc;
    printf("> %c %x:", type, function);
    for (int i = 0; i < size; i++) printf(" %02x", payload[i]);
    putchar('\n');
    bytes(data, size + 9);
    show_answers();
}
#define COMMAND(function, ...)                            \
    do {                                                  \
        const uint8_t payload[] = {__VA_ARGS__};          \
        packet('<', function, payload, sizeof(payload));  \
    } while (0)

static void show(void) {
    printf("= app %d source %d band %d channel %d analog %d arm %d ht %d osd %d\n", g_app_state, g_source_info.source,
           g_setting.source.hdzero_band, g_setting.scan.channel, g_setting.source.analog_channel,
           g_setting.ht.alarm_on_arm, elrs_headtracking_enabled(), channel_osd_sent);
}

static void show_osd(void) {
    for (int row = 0; row < HD_VMAX; row++) {
        for (int column = 0; column < HD_HMAX; column++) printf("%x ", elrs_osd[row][column]);
        putchar('\n');
    }
}

// Every channel, from every source, by number and by frequency.
static void channels(void) {
    static const int frequencies[] = {5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725, 5733, 5752, 5771, 5790, 5809,
                                      5828, 5847, 5866, 5705, 5685, 5665, 5645, 5885, 5905, 5925, 5945, 5740, 5760,
                                      5780, 5800, 5820, 5840, 5860, 5880, 5658, 5695, 5732, 5769, 5806, 5843, 5880,
                                      5917, 5362, 5399, 5436, 5473, 5510, 5547, 5584, 5621, 5333, 0};
    for (int mode = 0; mode < 5; mode++) {
        g_setting.source.auto_protocol_detect = mode == 3;
        g_setting.source.analog_module = mode == 4;
        for (int i = 0; i < 100; i++) {
            g_source_info.source = (source_t[]){SOURCE_HDZERO, SOURCE_AV_MODULE, SOURCE_HDMI_IN, SOURCE_HDZERO, SOURCE_AV_MODULE}[mode];
            g_app_state = i % 7 ? APP_STATE_VIDEO : APP_STATE_MAINMENU;
            g_setting.source.hdzero_band = i / 3 & 1;
            if (g_setting.source.hdzero_band && g_setting.scan.channel > 8) g_setting.scan.channel = 8;
            defer = i % 11 == 0;
            if (i < 50) COMMAND(MSP_SET_BAND_CHAN, i < 48 ? i : i * 4);
            else COMMAND(MSP_SET_FREQ, frequencies[i - 50], frequencies[i - 50] >> 8);
            defer = false;
            if (i % 11 == 0 && go_on) {
                puts("the recorder has stopped");
                go_on(go_on_with);
            }
            go_on = NULL;
            COMMAND(MSP_GET_BAND_CHAN);
            COMMAND(MSP_GET_FREQ);
            printf("own channel %d\n", msp_channel_update());
            show_answers();
            show();
        }
    }
}

static void random_packet(void) {
    uint8_t data[64];
    for (int i = 0; i < 64; i++) data[i] = next(256);
    static const int plain[] = {MSP_GET_REC_STATE, MSP_GET_VRX_MODE, MSP_SET_VRX_MODE, MSP_GET_RSSI,
                                MSP_GET_BAT_VOLTS, MSP_GET_VERSION, MSP_GET_BAND_CHAN, MSP_GET_FREQ, 0x1234};
    switch (next(12)) {
    case 0: packet('<', MSP_SET_BAND_CHAN, data, 1 + next(3)); break;
    case 1:
        g_app_state = next(3) ? APP_STATE_VIDEO : APP_STATE_MAINMENU;
        dvr_is_recording = next(2);
        record_pending = next(2);
        data[0] = next(2);
        data[1] = next(2) * next(4);
        data[2] = 0;
        packet('<', MSP_SET_REC_STATE, data, 3);
        skip_time(next(3));
        esp32_handler_timeout();
        break;
    case 2: packet('<', MSP_SET_HT_ENABLE, data, next(2)); break;
    case 3: packet('<', MSP_SET_DVR_NAME, (const uint8_t *)"WinterCup-Qual1-H2", next(19)); break;
    case 4: case 5: case 6: case 7:
        data[0] = next(20) ? 3 : next(7);
        data[1] = next(21);
        data[2] = next(55);
        packet('<', MSP_SET_OSD_ELEM, data, next(8) ? 4 + next(61) : next(5));
        break;
    case 8: bytes(data, next(20)); show_answers(); break;
    case 9: bytes((const uint8_t *)"$X<\0\0\3\xff\0$X?boot\n$M$X>", next(19)); bytes(data, 64); bytes(data, 64); show_answers(); break;
    default: packet('<', plain[next(9)], data, 0);
    }
    const bool release = !next(300);
    if (release || !next(60)) {
        COMMAND(MSP_SET_OSD_ELEM, release ? 1 : 4);
        show_osd();
    }
}

static void questions(void) {
    uint8_t data[32] = "";
    uint16_t size = 4;
    printf("nothing %d\n", msp_read_resposne(MSP_GET_BP_VERSION, &size, data));
    msp_send_packet(MSP_GET_BP_VERSION, MSP_PACKET_COMMAND, 0, NULL);
    show_answers();
    packet('>', MSP_GET_BP_VERSION, (const uint8_t *)"1.5.2", 5);
    int found = msp_read_resposne(MSP_GET_BP_VERSION, &size, data);
    printf("version %d %d '%s'\n", found, size, data);
    printf("again %d\n", msp_read_resposne(MSP_GET_BP_VERSION, &size, data));
    packet('>', MSP_GET_BP_STATUS, (const uint8_t *)"x", 1);
    printf("other %d\n", msp_read_resposne(MSP_GET_BP_VERSION, &size, data));
    packet('>', MSP_SET_MODE, (const uint8_t *)"P", 1);
    printf("mode %d\n", msp_await_resposne(MSP_SET_MODE, 1, (uint8_t *)"P", 50));
    packet('>', MSP_SET_MODE, (const uint8_t *)"F", 1);
    printf("mode %d\n", msp_await_resposne(MSP_SET_MODE, 1, (uint8_t *)"P", 50));
    packet('>', MSP_GET_BP_STATUS, (const uint8_t *)"P", 1);
    printf("mode %d\n", msp_await_resposne(MSP_SET_MODE, 1, (uint8_t *)"P", 50));
    packet('>', MSP_SET_MODE, (const uint8_t *)"P", 1);
    msp_send_packet(MSP_SET_MODE, MSP_PACKET_COMMAND, 1, (uint8_t *)"B"); // Forgets old answers.
    show_answers();
    printf("mode %d\n", msp_await_resposne(MSP_SET_MODE, 1, (uint8_t *)"P", 50));
}

static void on_pin(int number, bool high) {
    if (number == GPIO_ESP32_EN) printf("ESP32 %d\n", high);
}

static void watchdog(void) {
    elrs_watchdog_start();
    for (int i = 0; i < 12; i++) {
        if (i == 2) g_elrs_msp_busy_until = 0xffffffff;
        if (i == 4) g_elrs_msp_busy_until = 0;
        if (i == 6) packet('>', MSP_GET_BP_VERSION, (const uint8_t *)"1.5.2", 5);
        printf("tick %d\n", i);
        timer.timer_cb(&timer);
        show_answers();
    }
}

int main(void) {
    int port[2];
    if (pipe(port) || fcntl(port[0], F_SETFL, O_NONBLOCK)) return 1;
    answers = port[0];
    setvbuf(stdout, NULL, _IOFBF, 1 << 20);
    iic_init();
    g_setting = g_setting_defaults;
    g_battery.voltage = 12345;
    elrs_init();
    elrs_clear_osd();
    esp32_handler_set_uart(port[1]);

    COMMAND(MSP_SET_RTC, 126, 11, 27, 13, 14, 15);
    tracing = false;
    for (int i = 0; i < 9; i++) { // Only with the backpack and the option on.
        g_setting.elrs.enable = i & 1;
        g_setting.elrs.vtx_send_enable = i & 2;
        g_setting.elrs.vtx_sent_osd = i / 3;
        g_setting.elrs.vtx_sent_style = i & 1;
        channel_osd_sent = 0;
        elrs_send_vtx();
        vtx_sent_osd_show(false);
        msp_ht_update(1500, 1000 + i, 2000);
        show_answers();
        show();
    }
    g_setting.elrs.enable = g_setting.elrs.vtx_send_enable = true;
    channels();
    questions();
    for (int i = 0; i < 1500; i++) {
        random_packet();
        if (i % 20 == 0) show();
    }
    show_osd();
    pin = on_pin;
    watchdog();
    fflush(stdout);
    _exit(0);
}
