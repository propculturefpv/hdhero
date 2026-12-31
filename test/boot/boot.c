// What the app does from its start until the main loop has run for a while.
// Everything it calls is replaced. Each story has its own settings and its own
// process, and the threads take turns on a clock that moves only when all of them
// sleep. expected/ was recorded from main.c. That of the Goggles 2 is newer where the
// self-test is off: they do then more at the same time, and draw no menu before a video.
#define _GNU_SOURCE
#define OWN_DVR
#define OWN_OSD
#include "../source/app.h"
#include <dlfcn.h>
#include <semaphore.h>
#include <stdlib.h>
#include <sys/wait.h>

#include "bmi270/accel_gyro.h"
#include "core/elrs.h"
#include "core/ht.h"
#include "core/self_test.h"
#include "core/sleep_mode.h"
#include "driver/beep.h"
#include "driver/esp32.h"
#include "driver/fans.h"
#include "driver/gpadc.h"
#include "driver/gpio.h"
#include "driver/i2c.h"
#include "driver/it66021.h"
#include "driver/mcp3021.h"
#include "driver/rtc.h"
#include "driver/rtc6715.h"
#include "driver/tp2825.h"
#include "lang/language.h"
#include "platform/paths.h"
#include "ui/page_common.h"
#include "ui/page_source.h"
#include "ui/ui_osd_element_pos.h"
#include "ui/ui_statusbar.h"
#include "ui/ui_style.h"

extern int gif_cnt;
atomic_int g_init_done, g_bootup_sdcard_state;
setting_t g_setting;
hw_status_t g_hw_stat;
bool g_autoscan_exit;
progress_bar_t progress_bar;

// Taking turns. The main thread hands out the turns while it sleeps.
enum { MOST = 8 };
static struct {
    long until;
    bool used;
    sem_t go;
} threads[MOST];
static sem_t back;
static __thread int self = -1;
static long now;
static void run(int i) {
    sem_post(&threads[i].go);
    while (sem_wait(&back)) {}
}
static void wait_until(long until) {
    if (self >= 0) {
        threads[self].until = until;
        sem_post(&back);
        while (sem_wait(&threads[self].go)) {}
        return;
    }
    for (;;) {
        int first = -1;
        for (int i = 0; i < MOST; i++)
            if (threads[i].used && threads[i].until <= until && (first < 0 || threads[i].until < threads[first].until)) first = i;
        long next = first < 0 ? until : threads[first].until;
        skip_us(next - now);
        now = next;
        if (first < 0) return;
        run(first);
    }
}
struct start {
    void *(*function)(void *);
    void *argument;
    int index;
};
static void *body(void *data) {
    struct start start = *(struct start *)data;
    self = start.index;
    while (sem_wait(&threads[self].go)) {}
    void *result = start.function(start.argument);
    call("thread %d ends", self);
    threads[self].used = false;
    sem_post(&back);
    return result;
}
// The C code ends its threads with this.
void pthread_exit(void *result) {
    call("thread %d ends", self);
    threads[self].used = false;
    sem_post(&back);
    for (;;) pause();
}
int pthread_create(pthread_t *id, const pthread_attr_t *attributes, void *(*function)(void *), void *argument) {
    static struct start starts[MOST];
    int (*real)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *) = dlsym(RTLD_NEXT, "pthread_create");
    int i = 0;
    while (threads[i].used) i++;
    call("thread %d starts", i);
    starts[i] = (struct start){function, argument, i};
    threads[i].used = true;
    threads[i].until = now;
    sem_init(&threads[i].go, 0, 0);
    int result = real(id, attributes, body, &starts[i]);
    if (result) abort();
    run(i);
    return 0;
}

// Rounds of the main loop. Only those that differ from the one before are shown.
static FILE *out;
static char *round_text, *previous;
static size_t round_size;
static long rounds, same, end;
static void finish_round(void) {
    fclose(stdout);
    if (previous && !strcmp(previous, round_text)) {
        same++;
        free(round_text);
    } else {
        if (same) fprintf(out, "%ld times the same\n", same);
        same = 0;
        fprintf(out, "round %ld at %ld ms, count %d\n%s", rounds, now / 1000, gif_cnt, round_text);
        free(previous);
        previous = round_text;
    }
    rounds++;
    round_text = NULL;
    stdout = open_memstream(&round_text, &round_size);
}
static void on_sleep(long us) {
    if (self >= 0 || !g_init_done) call("%d sleeps %ld", self, us);
    else finish_round();
    if (self < 0 && end && now >= end) {
        if (same) fprintf(out, "%ld times the same\n", same);
        fprintf(out, "end\n");
        fflush(out);
        _exit(0);
    }
    if (rounds == 1 && !end) end = now + 18000000;
    wait_until(now + us);
}
static void take(unsigned most_ms) { wait_until(now + next(most_ms) * 1000L); }

// What it calls.
#define DO(name) \
    void name(void) { call(#name); }
#define GIVE(name) \
    int name(void) { return call(#name), 0; }
DO(dvr_trace_init) DO(dvr_init) DO(paths_init) DO(settings_init) DO(language_init) DO(vclk_phase_init) DO(pclk_phase_init)
DO(rtc_init) DO(iic_init) DO(gpio_init) GIVE(uart_init) DO(gpadc_init) DO(mcp3021_init) DO(input_device_init)
DO(hw_stat_init) DO(self_test) DO(enable_bmi270) DO(IT66021_init) DO(IT66121_init) DO(DM5680_req_ver) DO(elrs_init)
DO(ht_init) DO(beep_init) DO(lv_init) GIVE(style_init) GIVE(lvgl_init_porting) DO(main_menu_init) GIVE(statusbar_init)
DO(Display_UI_init) GIVE(osd_init) DO(ims_init) DO(ui_osd_element_pos_init) DO(ht_enable) DO(ht_disable)
DO(head_alarm_init) DO(dvr_poll) DO(main_menu_update) DO(rtc_persist_tick) DO(sleep_reminder)
DO(statubar_update) DO(osd_hdzero_update) DO(ims_update) DO(ui_osd_element_pos_update) DO(ht_detect_motion)
DO(source_status_timer) DO(enable_esp32) DO(elrs_watchdog_start)
DO(display_start_done) DO(osd_load_fonts)
void display_start(source_mode_t source, bool pal) { call("display start, mode %d, pal %d", source, pal); }
void HDZero_open(int narrow) { call("open HDZero %d", narrow); }
uint8_t hdzero_effective_bw() { return g_setting.source.hdzero_bw; }
static void analog_on(bool power, bool audio) { call("analog receiver %d %d", power, audio); }
static void analog_channel(int channel) { call("analog channel %d", channel); }
rtc6715_t rtc6715 = {.init = analog_on, .set_ch = analog_channel};

int create_threads() { return call("threads, source %d", g_source_info.source), 0; }
static void start_up(void) { call("screen on"); }
static void pattern(bool enable, uint8_t mode, uint8_t speed) { call("pattern %d %d %d", enable, mode, speed); }
screen_t screen = {.start_up = start_up, .pattern = pattern};

void settings_load(void) {
    g_setting.autoscan.source = next(6);
    g_setting.autoscan.last_source = next(6);
    g_setting.autoscan.status = next(3);
    g_setting.autoscan.load_from_boot = next(2);
    g_setting.source.auto_protocol_detect = next(2);
    g_setting.source.analog_format = next(2);
    g_setting.fans.top_speed = next(6);
    g_setting.ht.enable = next(2);
    g_setting.elrs.enable = next(4);
    // Not from `next`, which would change the other goggles. With the self-test, the
    // Goggles 2 start as the C version did.
    g_setting.storage.selftest = state % 4 == 0;
    g_source_info.source = 99;
    call("settings source %d last %d status %d boot %d dual %d format %d", g_setting.autoscan.source, g_setting.autoscan.last_source,
         g_setting.autoscan.status, g_setting.autoscan.load_from_boot, g_setting.source.auto_protocol_detect, g_setting.source.analog_format);
}
int settings_put_bool(char *section, char *key, bool value) { return call("save %s %s %d", section, key, value), 0; }
void TP2825_init(bool in, bool pal) { call("TP2825 %d %d", in, pal); }
void fans_top_setspeed(uint8_t speed) { call("fan %d", speed); }
void Analog_Module_Power(bool force) { call("module power %d", force); }
bool sdcard_mounted() {
    // The dial can be turned while the goggles start.
    if (!next(4)) g_init_done = -1;
    return next(2);
}
void beep_dur(int ms) { call("beep %d", ms); }
void app_state_push(app_state_t to) { call("state %d", to); }
static void switched(void) {
    call("source %d, pal %d %d, dual %d, card %d", g_source_info.source, g_hw_stat.av_pal[0], g_hw_stat.av_pal[1],
         g_setting.source.auto_protocol_detect, g_bootup_sdcard_state);
    take(9000);
}
void app_switch_to_hdzero(bool on) { call("hdzero %d", on), switched(); }
void app_switch_to_analog(bool in) { call("analog %d", in), switched(); }
void app_switch_to_hdmi_in() { call("hdmi"), switched(); }
void page_source_select_auto_detect() { call("dual"), switched(); }
void page_scannow_set_boot_scan_mode(int mode) { call("scan mode %d, exit %d", mode, g_autoscan_exit); }
void main_menu_show(bool on) { call("menu %d", on); }
void submenu_enter() {
    call("submenu, source %d", g_source_info.source);
    if (!next(3)) g_autoscan_exit = true;
}
void progress_bar_update() {
    call("bar %d", progress_bar.start);
    if (!next(60)) progress_bar.start = 0;
}

static const char *const notices[] = {"Stopping recording", "Display sleeps soon", "Battery low"};
static const char *notice(int kind) {
    static long until[3];
    static bool on[3];
    if (now >= until[kind]) on[kind] = !on[kind] && next(2), until[kind] = now + next(3000) * 1000L;
    return on[kind] ? notices[kind] : NULL;
}
const char *dvr_transition_status(void) { return notice(0); }
const char *display_sleep_notice(void) { return notice(1); }
const char *battery_alert_notice(void) { return notice(2); }
const char *translate_string(const char *text, lang_e lang) {
    static char translated[64];
    snprintf(translated, sizeof(translated), "%d:%s", lang, text);
    return translated;
}

const lv_font_t lv_font_montserrat_16 = {.line_height = 1}, lv_font_montserrat_26 = {.line_height = 2};
// Those of the menu, for the large displays and for the BoxPro.
const lv_font_t menu_small_bold_28 = {.line_height = 3}, menu_small_bold_19 = {.line_height = 4};
static char display, active, top, label;
#define NAME(o) ((void *)(o) == &active ? "screen" : (void *)(o) == &top ? "top" : (void *)(o) == &label ? "label" : "?")
// The C version had none. It must not change anything else.
void startup_screen_show(void) {}
void startup_screen_lit(void) {}
uint32_t lv_timer_handler(void) { return call("lvgl"), 0; }
lv_disp_t *lv_disp_get_default(void) { return (void *)&display; }
lv_obj_t *lv_disp_get_scr_act(lv_disp_t *d) { return (void *)&active; }
lv_obj_t *lv_disp_get_layer_top(lv_disp_t *d) { return (void *)&top; }
lv_theme_t *lv_theme_default_init(lv_disp_t *d, lv_color_t first, lv_color_t second, bool dark, const lv_font_t *font) {
    call("theme %d %08x %08x %d %d", (void *)d == &display, first.full, second.full, dark, font->line_height);
    return (void *)&label;
}
void lv_disp_set_theme(lv_disp_t *d, lv_theme_t *theme) { call("theme set %d %d", (void *)d == &display, (void *)theme == &label); }
void lv_obj_set_width(lv_obj_t *o, lv_coord_t width) { call("%s width %d", NAME(o), width); }
void lv_obj_set_style_text_font(lv_obj_t *o, const lv_font_t *font, lv_style_selector_t part) { call("%s font %d %x", NAME(o), font->line_height, part); }
lv_obj_t *lv_label_create(lv_obj_t *parent) { return call("label in %s", NAME(parent)), (void *)&label; }
void lv_label_set_text(lv_obj_t *o, const char *text) { call("%s says %s", NAME(o), text); }
void lv_obj_align(lv_obj_t *o, lv_align_t align, lv_coord_t x, lv_coord_t y) { call("%s align %d %d %d", NAME(o), align, x, y); }
void lv_obj_add_flag(lv_obj_t *o, lv_obj_flag_t flag) { call("%s flag %x", NAME(o), flag); }
void lv_obj_clear_flag(lv_obj_t *o, lv_obj_flag_t flag) { call("%s no flag %x", NAME(o), flag); }
#define STYLE(name, type, format, number) \
    void lv_obj_set_style_##name(lv_obj_t *o, type value, lv_style_selector_t part) { call("%s " #name " " format " %x", NAME(o), number, part); }
STYLE(text_align, lv_text_align_t, "%d", value)
STYLE(bg_color, lv_color_t, "%08x", value.full)
STYLE(text_color, lv_color_t, "%08x", value.full)
STYLE(bg_opa, lv_opa_t, "%d", value)
STYLE(pad_left, lv_coord_t, "%d", value)
STYLE(pad_right, lv_coord_t, "%d", value)
STYLE(pad_top, lv_coord_t, "%d", value)
STYLE(pad_bottom, lv_coord_t, "%d", value)

// Before main, which belongs to the app here. Each story returns from this.
__attribute__((constructor)) static void stories(void) {
    for (unsigned i = 1; i <= 300; i++) {
        printf("== story %d\n", i);
        fflush(stdout);
        pid_t child = fork();
        if (!child) {
            state = i * 7919;
            // Every other one over the video, where the notice is a box and no strip.
            if (i % 2) g_app_state = APP_STATE_VIDEO;
            tracing = false;
            freeze_time();
            sleeping = on_sleep;
            sem_init(&back, 0, 0);
            alarm(20);
            out = stdout;
            stdout = open_memstream(&round_text, &round_size);
            return;
        }
        int status;
        waitpid(child, &status, 0);
        if (status) printf("it ended with %x\n", status);
    }
    fflush(stdout);
    _exit(0);
}
