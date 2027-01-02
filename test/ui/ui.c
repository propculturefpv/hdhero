// The whole menu with the real LVGL: random stories in which somebody turns the
// dial and presses the buttons while cards, signals and batteries come and go.
// After each step it prints what changed on the screen and in the settings, and a
// sum of all pixels. expected/ was recorded from the C version of the menu.
//
// What the menu calls outside of it is replaced where it would touch hardware or
// take long. Everything is on a virtual clock, and threads take turns. Each story
// has its own process and sees only a small tree of files, so it needs chroot.
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <fcntl.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "core/app_state.h"
#include "core/battery.h"
#include "core/common.hh"
#include "core/dvr.h"
#include "core/elrs.h"
#include "core/esp32_flash.h"
#include "core/ht.h"
#include "core/input_device.h"
#include "core/input_device_internal.h"
#include "core/osd.h"
#include "core/scan_core.h"
#include "core/settings.h"
#include "core/sleep_mode.h"
#include "core/spectrum.h"
#include "driver/beep.h"
#include "driver/dm5680.h"
#include "driver/dm6302.h"
#include "driver/esp32.h"
#include "driver/fans.h"
#include "driver/fbtools.h"
#include "driver/hardware.h"
#include "driver/i2c.h"
#include "driver/nct75.h"
#include "driver/rtc.h"
#include "driver/rtc6715.h"
#include "driver/screen.h"
#include "player/media.h"
#include "player/wav_test.h"
#include "ui/page_imagesettings.h"
#include "ui/page_playback.h"
#include "core/thread.h"
#include "lang/language.h"
#include "ui/page_fans.h"
#include "ui/page_scannow.h"
#include "ui/page_source.h"
#include "ui/page_storage.h"
#include "ui/page_version.h"
#include "ui/ui_fw_notice.h"
#include "ui/ui_image_setting.h"
#include "ui/ui_main_menu.h"
#include "ui/ui_osd_element_pos.h"
#include "ui/ui_porting.h"
#include "ui/ui_statusbar.h"
#include "ui/ui_style.h"
#include "util/sdcard.h"
#include "util/system.h"
#include "util/update_monitor.h"

static uint32_t state;
static unsigned next(unsigned below) {
    uint32_t x = state += 0x9e3779b9; // SplitMix32
    x = (x ^ x >> 16) * 0x21f0aaad;
    x = (x ^ x >> 15) * 0x735a2d97;
    return (x ^ x >> 15) % below;
}

static void say(const char *format, ...) {
    va_list args;
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    putchar('\n');
}

// ---------------------------------------------------------------- turns and time

enum { MOST = 12 };
static struct {
    long until;
    bool used;
    pthread_t id;
    void *(*function)(void *);
    void *argument;
    sem_t go;
} threads[MOST];
static sem_t back;
static __thread int self = -1;
static long now; // us

// A star for calls with the mutex of LVGL.
static pthread_mutex_t *const mutex = &lvgl_mutex;
static int held_by = -2;
#define CALL(format, ...) say("%s%d: " format, held_by == self ? "*" : "", self, ##__VA_ARGS__)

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
        if (first < 0) break;
        if (threads[first].until > now) now = threads[first].until;
        run(first);
    }
    now = until;
}
static void finish_thread(void) {
    threads[self].used = false;
    sem_post(&back);
}
static void *body(void *data) {
    self = (int)(intptr_t)data;
    while (sem_wait(&threads[self].go)) {}
    void *result = threads[self].function(threads[self].argument);
    finish_thread();
    return result;
}
void pthread_exit(void *result) {
    finish_thread();
    for (;;) pause();
}
int pthread_create(pthread_t *id, const pthread_attr_t *attributes, void *(*function)(void *), void *argument) {
    static int (*real)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
    if (!real) real = dlsym(RTLD_NEXT, "pthread_create");
    int i = 0;
    while (threads[i].used) i++;
    threads[i].function = function;
    threads[i].argument = argument;
    threads[i].used = true;
    threads[i].until = now;
    sem_init(&threads[i].go, 0, 0);
    if (real(id, attributes, body, (void *)(intptr_t)i)) abort();
    threads[i].id = *id;
    return 0;
}
int pthread_join(pthread_t id, void **result) {
    static int (*real)(pthread_t, void **);
    if (!real) real = dlsym(RTLD_NEXT, "pthread_join");
    for (int i = 0; i < MOST; i++)
        while (threads[i].used && pthread_equal(threads[i].id, id)) wait_until(now + 1000);
    return real(id, result);
}
int pthread_mutex_lock(pthread_mutex_t *m) {
    static int (*real)(pthread_mutex_t *);
    if (!real) real = dlsym(RTLD_NEXT, "pthread_mutex_lock");
    if (m != mutex) return real(m);
    if (held_by == self) {
        say("WRONG: locks twice");
        fflush(stdout);
        _exit(1);
    }
    while (pthread_mutex_trylock(m)) wait_until(now + 1000);
    held_by = self;
    return 0;
}
int pthread_mutex_unlock(pthread_mutex_t *m) {
    static int (*real)(pthread_mutex_t *);
    if (!real) real = dlsym(RTLD_NEXT, "pthread_mutex_unlock");
    if (m == mutex) held_by = -2;
    return real(m);
}

static const time_t start_time = 1750000000; // In June 2025.
int clock_gettime(clockid_t clock, struct timespec *t) {
    t->tv_sec = now / 1000000 + (clock == CLOCK_REALTIME ? start_time : 100);
    t->tv_nsec = now % 1000000 * 1000;
    return 0;
}
int gettimeofday(struct timeval *t, void *zone) {
    t->tv_sec = start_time + now / 1000000;
    t->tv_usec = now % 1000000;
    return 0;
}
time_t time(time_t *t) {
    const time_t result = start_time + now / 1000000;
    if (t) *t = result;
    return result;
}
int usleep(useconds_t us) { return wait_until(now + us), 0; }
unsigned sleep(unsigned s) { return wait_until(now + s * 1000000L), 0; }
int nanosleep(const struct timespec *t, struct timespec *rest) { return wait_until(now + t->tv_sec * 1000000 + t->tv_nsec / 1000), 0; }
int clock_nanosleep(clockid_t clock, int flags, const struct timespec *t, struct timespec *rest) { return nanosleep(t, rest); }

// --------------------------------------------------------- what is around the menu

int log_printf(const char *file, const char *func, int line, const int level, const char *format, ...) { return 0; }
void log_line(const char *file, const char *func, int line, int level, const char *text) {}

static struct {
    bool card, card_mounted, card_full, card_dirty, clock_battery, low, alert, defers, no_media, sound_fails, backpack, bad_loader, quiet;
    int free, voltage, warning, hz, fail, version;
    uint32_t signals;
} world;

static void vary_world(bool all) {
#define VARY(field, value) \
    if (all || !next(12)) world.field = value
    VARY(card, next(4));
    VARY(card_mounted, world.card && next(6));
    VARY(card_full, !next(6));
    VARY(card_dirty, !next(5));
    VARY(free, next(3) ? next(120000) : next(900));
    VARY(clock_battery, next(2));
    VARY(voltage, 60 + next(200));
    VARY(low, !next(4));
    VARY(alert, !next(4));
    VARY(warning, next(5));
    VARY(defers, !next(5));
    VARY(no_media, !next(5));
    VARY(sound_fails, !next(4));
    VARY(backpack, next(2));
    VARY(bad_loader, !next(3));
    VARY(fail, next(5));
    VARY(version, next(200));
    VARY(signals, next(65536));
#define SET(place, value) \
    if (all || !next(12)) place = value
    SET(g_sdcard_enable, world.card_mounted);
    SET(g_sdcard_ready, world.card_mounted && next(5));
    SET(dvr_is_recording, !next(6));
    SET(g_source_info.hdmi_in_status, next(2));
    SET(g_source_info.av_in_status, next(2));
    SET(g_source_info.av_bay_status, next(2));
    SET(g_source_info.source, next(4));
    SET(g_latency_locked, next(2));
    for (int i = 0; i < 2; i++) {
        SET(rx_status[i].rx_valid, next(2));
        SET(rx_status[i].rx_ver, next(256));
        SET(rx_status[i].rx_rssi[0], next(256));
        SET(rx_status[i].rx_rssi[1], next(256));
        SET(g_hw_stat.av_pal[i], next(2));
        SET(g_hw_stat.av_valid[i], next(2));
    }
    SET(g_hw_stat.hdmiin_vtmg, next(7));
    SET(g_hw_stat.hdmiin_valid, next(2));
    SET(g_battery.type, 2 + next(5));
    SET(g_battery.voltage, 6000 + next(20000));
    SET(g_temperature.top, next(900));
    SET(g_temperature.left, next(900));
    SET(g_temperature.right, next(900));
    SET(fan_speed.top, next(6));
    SET(fan_speed.left, next(10));
    SET(fan_speed.right, next(10));
}

// Always the same for the same question, as long as the world is.
static unsigned answer(unsigned question, unsigned below) {
    uint32_t x = (question + 1) * 2654435761u ^ world.signals * 40503u;
    x ^= x >> 13, x *= 1103515245, x ^= x >> 16;
    return x % below;
}

static void (*go_on)(uintptr_t);
static uintptr_t go_on_with;
bool dvr_defer_transition(void (*resume)(uintptr_t), uintptr_t argument) {
    if (!world.defers) return false;
    CALL("wait for the recorder, then with %d", (int)argument);
    go_on = resume, go_on_with = argument;
    return true;
}
bool dvr_input_blocked(void) { return go_on; }

static void leave_menu(const char *name, int argument) {
    CALL("source %s %d", name, argument);
    g_app_state = APP_STATE_VIDEO;
    main_menu_show(false);
}
void app_switch_to_menu(void) {
    CALL("menu");
    if (g_app_state == APP_STATE_IMS) ims_save(), set_slider_value();
    g_app_state = APP_STATE_MAINMENU;
    image_settings_apply(SETTING_IMAGE_SOURCE_HDZERO);
    lvgl_switch_to_1080p();
    exit_tune_channel();
    g_bShowIMS = false;
    main_menu_show(true);
    g_sdcard_det_req = true;
}
void app_switch_to_hdzero(bool is_default) {
    leave_menu("hdzero", is_default);
    progress_bar.start = 0;
}
void app_switch_to_analog(bool is_av_in) {
    leave_menu("analog", is_av_in);
    lvgl_switch_to_720p();
}
void app_switch_to_hdmi_in(void) { leave_menu("hdmi", 0); }
void app_exit_menu(void) { leave_menu("last", g_source_info.source); }

#define DO(name) \
    void name(void) { CALL(#name); }
#define DO_INT(name) \
    void name(int a) { CALL(#name " %d", a); }
#define DO_BYTE(name) \
    void name(uint8_t a) { CALL(#name " %d", a); }
#define DO_BOOL(name) \
    void name(bool a) { CALL(#name " %d", a); }
DO(HDZero_Close) DO(battery_init) DO(disable_esp32) DO(enable_esp32) DO(dvr_clear_race_label) DO(dvr_star) DO(dvr_toggle)
DO(dvr_mute_live_audio) DO(dvr_restore_live_audio) DO(elrs_send_vtx) DO(go_sleep) DO(ht_calibrate) DO(ht_disable) DO(ht_enable)
DO(ht_set_alarm_angle) DO(ht_set_center_position) DO(msp_cancel_await) DO(osd_toggle) DO(osd_update_element_positions)
DO(sdcard_update_free_size) DO(loader_port_close) DO(wake_up)
DO_INT(HDZero_open) DO_INT(beep_dur) DO_INT(ht_set_maxangle) DO_INT(dvr_set_dvr_audio_volume) DO_INT(dvr_set_live_audio_volume)
DO_INT(dvr_set_linein_gain) DO_INT(dvr_set_mic_gain)
DO_BYTE(Set_Brightness) DO_BYTE(Set_Contrast) DO_BYTE(Set_Saturation) DO_BYTE(dvr_select_audio_source) DO_BYTE(fans_left_setspeed)
DO_BYTE(fans_right_setspeed) DO_BYTE(fans_top_setspeed) DO_BYTE(tune_channel)
DO_BOOL(Analog_Module_Power) DO_BOOL(dvr_enable_line_out) DO_BOOL(dvr_trace_set_enabled) DO_BOOL(vtx_sent_osd_show)
#ifndef HDZGOGGLE
DO(scan_core_notify_analog_powered_off) DO(scan_core_notify_analog_powered_on)
#endif
void dvr_update_vi_conf(video_resolution_t format) { CALL("dvr_update_vi_conf %d", format); }
void exit_tune_channel(void) {}
void DM5680_ReadReg(uint8_t page, uint8_t addr) { CALL("DM5680_ReadReg %x %x", page, addr); }
void DM5680_WriteReg(uint8_t page, uint8_t addr, uint8_t data) { CALL("DM5680_WriteReg %x %x %x", page, addr, data); }
bool dvr_live_audio_is_enabled(void) { return world.hz & 1; }
hw_revision_t getHwRevision(void) { return HW_REV_2; }
uint8_t i2c_read(int port, uint8_t device, uint8_t reg) { return world.version; }
void get_bmi270(struct bmi2_sens_data *data) {}
int16_t *ht_get_channels(void) {
    static int16_t channels[3];
    for (int i = 0; i < 3; i++) channels[i] = 1000 + answer(i, 1000);
    return channels;
}
bool battery_is_low(void) { return world.low; }
bool battery_alert_active(void) { return world.alert; }
bool battery_alert_ack(void) { return world.alert ? CALL("battery_alert_ack"), world.alert = false, true : false; }
battery_warn_level_t battery_warn_level(void) { return world.warning; }
void battery_get_voltage_str(char *text) { sprintf(text, "%d.%dV", world.voltage / 10, world.voltage % 10); }

bool sdcard_inserted(void) { return world.card; }
bool sdcard_mounted(void) { return world.card_mounted; }
bool sdcard_is_full(void) { return world.card_full; }
bool sdcard_filesystem_dirty(void) { return world.card_dirty; }
int sdcard_free_size(void) { return world.free; }
int rtc_has_battery(void) { return world.clock_battery ? 0 : -19; }
void rtc_get_clock(struct rtc_date *date) {
    const time_t t = time(NULL);
    struct tm tm;
    gmtime_r(&t, &tm);
    *date = (struct rtc_date){tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec};
}
void rtc_set_clock(const struct rtc_date *d) { CALL("clock = %d-%d-%d %d:%d:%d", d->year, d->month, d->day, d->hour, d->min, d->sec); }

static int tuned;
static void analog_init(bool power, bool audio) { CALL("analog power %d audio %d", power, audio); }
static void analog_tune(int channel) { CALL("analog channel %d", tuned = channel); }
rtc6715_t rtc6715 = {.init = analog_init, .set_ch = analog_tune};
int rtc6715_get_rssi(void) { return answer(500 + tuned, 1200); }
static void take(long ms) { wait_until(now + ms * 1000); }
bool scan_probe_hdzero(uint8_t band, uint8_t channel, uint8_t *gain, bool *valid) {
    CALL("probe hdzero %d %d", band, channel);
    take(100);
    *gain = answer(100 + band * 20 + channel, 100);
    *valid = !world.quiet && !answer(200 + band * 20 + channel, 3);
    return *valid;
}
#ifndef HDZGOGGLE
bool scan_probe_analog(uint8_t channel, uint16_t *mv, bool *valid) {
    CALL("probe analog %d", channel);
    take(50);
    *mv = answer(300 + channel, 1300);
    *valid = !world.quiet && !answer(400 + channel, 3);
    return *valid;
}
scan_result_t scan_probe_both(const scan_freq_entry_t *entry) {
    CALL("probe both %d", entry->freq_mhz);
    take(150);
    if (world.quiet) return (scan_result_t){0};
    return (scan_result_t){answer(entry->freq_mhz, 3), answer(entry->freq_mhz + 1, 101), answer(entry->freq_mhz + 2, 100), answer(entry->freq_mhz + 3, 1300),
                           answer(entry->freq_mhz + 4, 2)};
}
static struct { bool on; int from, to, step, reset; } sweep;
void spectrum_start(uint16_t from, uint16_t to, uint16_t step) {
    CALL("spectrum %d to %d by %d", from, to, step);
    sweep.on = true, sweep.from = from, sweep.to = to, sweep.step = step;
}
void spectrum_stop(void) { CALL("spectrum off"), sweep.on = false; }
bool spectrum_is_running(void) { return sweep.on; }
void spectrum_reset_peaks(void) { CALL("spectrum peaks"), sweep.reset++; }
void spectrum_get(spectrum_t *out) {
    memset(out, 0, sizeof(*out));
    out->start_mhz = sweep.from, out->stop_mhz = sweep.to, out->step_mhz = sweep.step;
    out->running = sweep.on, out->fast_adc = world.clock_battery;
    out->sweeps = now / 700000, out->sweep_ms = 700;
    for (int f = sweep.from; sweep.step && f <= sweep.to && out->bin_count < SPECTRUM_MAX_BINS; f += sweep.step) {
        const int mv = answer(f, 1100);
        out->bins[out->bin_count++] = (spectrum_bin_t){f, mv, mv + answer(f + sweep.reset, 200)};
    }
}
#endif

void msp_send_packet(uint16_t function, mspPacketType_e type, uint16_t size, uint8_t *data) {
    printf("%s%d: msp %x %c", held_by == self ? "*" : "", self, function, type);
    for (int i = 0; i < size; i++) printf(" %02x", data[i]);
    putchar('\n');
}
bool msp_read_resposne(uint16_t function, uint16_t *size, uint8_t *data) {
    if (!world.backpack) return false;
    char text[40];
    const int length = snprintf(text, sizeof(text), "1.%d.%d", world.version, function);
    if (*size > length) *size = length;
    memcpy(data, text, *size);
    if (function == MSP_GET_BP_STATUS) data[0] = world.version; // Flags.
    return true;
}
mspAwaitResposne_e msp_await_resposne(uint16_t function, uint16_t size, uint8_t *data, uint32_t ms) {
    CALL("msp wait %x size %d for %u ms, %.*s", function, size, ms, data ? size : 0, data ? (char *)data : "");
    take(world.backpack ? 30 : ms);
    return !world.backpack ? AWAIT_TIMEDOUT : world.fail == 1 ? AWAIT_CANCELLED : world.fail == 2 ? AWAIT_FAILED : AWAIT_SUCCESS;
}
bool msp_channel_update(void) { return CALL("msp_channel_update"), world.backpack; }

#define LOADER(name, format, ...) \
    { CALL(#name " " format, ##__VA_ARGS__); return take(50), world.bad_loader && !next(3) ? ESP_LOADER_ERROR_TIMEOUT : ESP_LOADER_SUCCESS; }
esp_loader_error_t loader_port_init(void) LOADER(loader_port_init, "")
esp_loader_error_t esp_loader_connect(esp_loader_connect_args_t *a) LOADER(esp_loader_connect, "%d %d", a->sync_timeout, a->trials)
esp_loader_error_t esp_loader_flash_start(uint32_t offset, uint32_t size, uint32_t block) LOADER(esp_loader_flash_start, "%x %u %u", offset, size, block)
esp_loader_error_t esp_loader_flash_write(void *data, uint32_t size) LOADER(esp_loader_flash_write, "%u %02x", size, *(uint8_t *)data)
esp_loader_error_t esp_loader_flash_finish(bool reboot) LOADER(esp_loader_flash_finish, "%d", reboot)
target_chip_t esp_loader_get_target(void) { return world.fail == 3 ? ESP8266_CHIP : ESP32_CHIP; }

// The newest first, as in the recordings. Linux 6.6 has turned the order of files in
// memory around, and some pages show names as they come.
static int newest_first(const void *a, const void *b) {
    const ino_t x = ((const struct dirent *)a)->d_ino, y = ((const struct dirent *)b)->d_ino;
    return (x < y) - (x > y);
}
static struct listing {
    DIR *dir;
    struct dirent *entries;
    int count, next;
} listings[16];
struct dirent *readdir(DIR *dir) {
    static struct dirent *(*real)(DIR *);
    if (!real) real = dlsym(RTLD_NEXT, "readdir");
    struct listing *l = listings, *end = l + sizeof(listings) / sizeof(*l);
    while (l < end && l->dir != dir) l++;
    if (l == end) {
        for (l = listings; l->dir;) l++;
        *l = (struct listing){.dir = dir};
        for (struct dirent *e; (e = real(dir)); l->count++) {
            l->entries = realloc(l->entries, (l->count + 1) * sizeof(*e));
            memcpy(l->entries + l->count, e, e->d_reclen < sizeof(*e) ? e->d_reclen : sizeof(*e));
        }
        if (l->count) qsort(l->entries, l->count, sizeof(*l->entries), newest_first);
    }
    return l->next < l->count ? l->entries + l->next++ : NULL;
}
struct dirent64 *readdir64(DIR *dir) { return (struct dirent64 *)readdir(dir); } // What Rust uses.
int closedir(DIR *dir) {
    static int (*real)(DIR *);
    if (!real) real = dlsym(RTLD_NEXT, "closedir");
    for (struct listing *l = listings; l < listings + sizeof(listings) / sizeof(*l); l++) {
        if (l->dir == dir) free(l->entries), *l = (struct listing){0};
    }
    return real(dir);
}

static void write_file(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    if (!f) return;
    fputs(text, f);
    fclose(f);
}
#define ICON "/mnt/app/resource/OSD/GOGGLE/videoicon.jpg"
static void copy(const char *from, const char *to) {
    static char data[1 << 16];
    FILE *f = fopen(from, "r"), *t = fopen(to, "w");
    if (!f || !t) abort();
    fwrite(data, 1, fread(data, 1, sizeof(data), f), t);
    fclose(f), fclose(t);
}
int system_exec(const char *command) {
    CALL("$ %s", command);
    DIR *dir = strncmp(command, "cp /mnt/extsd/", 14) ? NULL : opendir("/mnt/extsd/DCIM/100HDZRO");
    for (struct dirent *e; dir && (e = readdir(dir));) {
        char from[600], to[300];
        snprintf(from, sizeof(from), "/mnt/extsd/DCIM/100HDZRO/%s", e->d_name);
        snprintf(to, sizeof(to), "/tmp/%s", e->d_name);
        if (strstr(from, ".jpg")) copy(from, to);
    }
    if (dir) closedir(dir);
    if (strstr(command, "formatsd.sh") || strstr(command, "chkfixsd.sh")) {
        // It works in the background and writes these when it is done.
        const char *name = strstr(command, "formatsd.sh") ? "mkfs" : "fsck";
        char path[40], text[80];
        snprintf(path, sizeof(path), "/tmp/%s.log", name);
        snprintf(text, sizeof(text), "%s says %d\nand more", name, world.version);
        if (world.fail != 4) write_file(path, text);
        snprintf(path, sizeof(path), "/tmp/%s.result", name);
        snprintf(text, sizeof(text), "%d", world.fail ? 0 : 1 + world.version % 3);
        if (world.fail < 3) write_file(path, text);
    }
    return world.fail == 4 && !next(3) ? 256 : 0;
}
int system_script(const char *path) { return CALL("script %s", path), 0; }
update_result_t update_monitor_run(const char *command) {
    CALL("update $ %s", command);
    static const char *const steps[] = {"1", "6", "45", "100"};
    for (int i = 0; i < 4; i++) {
        write_file("/tmp/progress_goggle", steps[i]);
        write_file("/tmp/progress_goggle_secs", i == 1 ? "3" : "0");
        write_file("/tmp/progress_vtx", steps[i]);
        take(1500);
    }
    const char *read_back = (const char *[]){"new", "old"}[answer(701, 4) == 0];
    if (strstr(command, "vtx")) write_file("/tmp/HDZERO_TX.bin", "new"), write_file("/tmp/HDZERO_TX_RB.bin", read_back);
    return answer(700, 5);
}

struct media { notify_cb_t notify; };
static struct media clip;
static bool plays;
static int clip_time;
media_t *media_instantiate(char *path, notify_cb_t notify) {
    CALL("play %s", path);
    if (world.no_media) return NULL;
    if (plays) say("WRONG: two clips");
    plays = true, clip_time = 0, clip.notify = notify;
    return (media_t *)&clip;
}
void media_exit(media_t *m) { CALL("play no more"), plays = false; }
void media_control(media_t *m, player_cmd_t *command) {
    CALL("player %d %d", command->opt, command->params);
    if (command->opt == PLAYER_SEEK) clip_time = command->params;
}
int wav_test_play(const char *path) { return CALL("sound %s", path), take(1200), world.sound_fails ? -1 : 0; }
int wav_test_record(const char *path, int seconds) { return CALL("record %s for %d", path, seconds), take(seconds * 1000), world.sound_fails ? -1 : 0; }

// ------------------------------------------------------------------- the screen

static uint32_t frame[DRAW_HOR_RES_FHD * DRAW_VER_RES_FHD];
int fb_open(PFBDEV device) {
    CALL("fb_open %s", device->dev);
    device->fb_mem = frame;
    return 0;
}
static unsigned frames;
void fb_sync(PFBDEV device) { frames++; }

static const char *name_of(const void *address) {
    Dl_info info;
    static char text[40];
    if (!address) return "none";
    if (dladdr(address, &info) && info.dli_sname && info.dli_saddr == address) return info.dli_sname;
    // Such as the arrow in a drop-down list.
    snprintf(text, sizeof(text), "\"%.30s\"", (const char *)address);
    return text;
}
static const char *color(lv_color_t c) {
    static char text[4][10];
    static int i;
    i = (i + 1) % 4;
    snprintf(text[i], sizeof(text[i]), "%06x", c.full & 0xffffff);
    return text[i];
}

static struct { char *text; size_t size; } trees[2];
static void show_part(FILE *f, lv_obj_t *o, lv_part_t part) {
    const lv_opa_t opacity = lv_obj_get_style_bg_opa(o, part);
    if (opacity) fprintf(f, " bg %s/%d", color(lv_obj_get_style_bg_color(o, part)), opacity);
    if (lv_obj_get_style_border_width(o, part))
        fprintf(f, " border %d %s %x/%d", lv_obj_get_style_border_width(o, part), color(lv_obj_get_style_border_color(o, part)),
                lv_obj_get_style_border_side(o, part), lv_obj_get_style_border_opa(o, part));
    if (lv_obj_get_style_radius(o, part)) fprintf(f, " radius %d", lv_obj_get_style_radius(o, part));
    if (lv_obj_get_style_outline_width(o, part)) fprintf(f, " outline %d", lv_obj_get_style_outline_width(o, part));
    if (lv_obj_get_style_shadow_width(o, part)) fprintf(f, " shadow %d", lv_obj_get_style_shadow_width(o, part));
}
static void show_text_style(FILE *f, lv_obj_t *o, lv_part_t part) {
    fprintf(f, " %s %s/%d align %d", name_of(lv_obj_get_style_text_font(o, part)), color(lv_obj_get_style_text_color(o, part)),
            lv_obj_get_style_text_opa(o, part), lv_obj_get_style_text_align(o, part));
}
static void show(FILE *f, lv_obj_t *o, int depth) {
    if (lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) {
        fprintf(f, "%*shidden\n", depth, "");
        return;
    }
    static const struct { const lv_obj_class_t *is; const char *name; } classes[] = {
        {&lv_label_class, "label"}, {&lv_img_class, "image"}, {&lv_gif_class, "gif"}, {&lv_slider_class, "slider"}, {&lv_bar_class, "bar"},
        {&lv_dropdown_class, "dropdown"}, {&lv_dropdownlist_class, "list"}, {&lv_textarea_class, "textarea"}, {&lv_btnmatrix_class, "buttons"},
        {&lv_btn_class, "button"}, {&lv_switch_class, "switch"}, {&lv_menu_class, "menu"}, {&lv_canvas_class, "canvas"}, {&lv_line_class, "line"},
        {&lv_chart_class, "chart"}, {&lv_msgbox_class, "msgbox"}, {&lv_table_class, "table"}, {&lv_obj_class, "object"},
    };
    const char *kind = "other";
    const lv_obj_class_t *class = lv_obj_get_class(o);
    for (unsigned i = 0; i < sizeof(classes) / sizeof(*classes); i++)
        if (classes[i].is == class) kind = classes[i].name;
    fprintf(f, "%*s%s %d,%d %dx%d", depth, "", kind, o->coords.x1, o->coords.y1, lv_obj_get_width(o), lv_obj_get_height(o));
    fprintf(f, " flags %x state %x", o->flags, lv_obj_get_state(o));
    if (lv_obj_get_scroll_x(o) || lv_obj_get_scroll_y(o)) fprintf(f, " scroll %d,%d", lv_obj_get_scroll_x(o), lv_obj_get_scroll_y(o));
    show_part(f, o, LV_PART_MAIN);
    const int l = lv_obj_get_style_pad_left(o, 0), r = lv_obj_get_style_pad_right(o, 0), t = lv_obj_get_style_pad_top(o, 0), b = lv_obj_get_style_pad_bottom(o, 0);
    if (l | r | t | b) fprintf(f, " pad %d %d %d %d", l, r, t, b);
    if (class == &lv_label_class) {
        show_text_style(f, o, LV_PART_MAIN);
        fprintf(f, " long %d recolor %d", lv_label_get_long_mode(o), lv_label_get_recolor(o));
        // On one line, or behavior.py takes the others for something that the menu did.
        fprintf(f, " \"");
        for (const char *c = lv_label_get_text(o); *c; c++) *c == '\n' ? fprintf(f, "\\n") : fputc(*c, f);
        fprintf(f, "\"");
    } else if (class == &lv_img_class || class == &lv_gif_class) {
        const void *source = lv_img_get_src(o);
        if (source && lv_img_src_get_type(source) == LV_IMG_SRC_FILE) fprintf(f, " %s", (const char *)source);
        else if (class == &lv_img_class) fprintf(f, " %s", name_of(source));
        fprintf(f, " zoom %d opa %d", lv_img_get_zoom(o), lv_obj_get_style_img_opa(o, 0));
        if (lv_obj_get_style_img_recolor_opa(o, 0)) fprintf(f, " recolor %s/%d", color(lv_obj_get_style_img_recolor(o, 0)), lv_obj_get_style_img_recolor_opa(o, 0));
    } else if (class == &lv_slider_class || class == &lv_bar_class) {
        fprintf(f, " %d of %d to %d, fill", lv_bar_get_value(o), lv_bar_get_min_value(o), lv_bar_get_max_value(o));
        show_part(f, o, LV_PART_INDICATOR);
        if (class == &lv_slider_class) fprintf(f, ", knob"), show_part(f, o, LV_PART_KNOB);
    } else if (class == &lv_dropdown_class) {
        show_text_style(f, o, LV_PART_MAIN);
        fprintf(f, " %d of \"%s\" says \"%s\"", lv_dropdown_get_selected(o), lv_dropdown_get_options(o), lv_dropdown_get_text(o) ? lv_dropdown_get_text(o) : "");
    } else if (class == &lv_textarea_class) {
        show_text_style(f, o, LV_PART_MAIN);
        fprintf(f, " \"%s\" cursor %d", lv_textarea_get_text(o), lv_textarea_get_cursor_pos(o));
    } else if (class == &lv_btnmatrix_class) {
        fprintf(f, " button %d", lv_btnmatrix_get_selected_btn(o));
    }
    fputc('\n', f);
    for (unsigned i = 0; i < lv_obj_get_child_cnt(o); i++) show(f, lv_obj_get_child(o, i), depth + 1);
}

// Lines that were not there before, and how many are.
static void show_changes(void) {
    free(trees[0].text);
    trees[0] = trees[1];
    FILE *f = open_memstream(&trees[1].text, &trees[1].size);
    show(f, lv_scr_act(), 0);
    show(f, lv_layer_top(), 0);
    show(f, lv_layer_sys(), 0);
    fclose(f);
    int lines = 0;
    const char *old = trees[0].text ? trees[0].text : "";
    for (const char *line = trees[1].text, *end; *line; line = end + 1, lines++) {
        end = strchr(line, '\n');
        // Go on after the same line in the old tree, or show this one.
        const char *p = old;
        while (*p && strncmp(p, line, end - line + 1)) p = strchr(p, '\n') + 1;
        if (*p) old = p + (end - line + 1);
        else printf("%.*s\n", (int)(end - line), line);
    }
    printf("%d lines, ", lines);
    lv_refr_now(NULL);
    uint32_t sum = 1;
    const lv_disp_t *disp = lv_disp_get_default();
    const int size = (lv_disp_get_hor_res((lv_disp_t *)disp) - DISP_OVERSCAN) * (lv_disp_get_ver_res((lv_disp_t *)disp) - DISP_OVERSCAN);
    for (int i = 0; i < size; i++) sum = (sum ^ frame[i]) * 16777619;
    printf("pixels %08x\n", sum);
}

static void show_file(const char *path, char **before) {
    char *text = NULL;
    size_t size;
    FILE *f = fopen(path, "r");
    if (f) {
        FILE *all = open_memstream(&text, &size);
        for (int c; (c = fgetc(f)) != EOF;) fputc(c, all);
        fclose(all);
        fclose(f);
    }
    if ((text != NULL) != (*before != NULL) || (text && strcmp(text, *before))) {
        say("file %s%s", path, text ? "" : " is gone");
        const char *old = *before ? *before : "";
        for (char *line = text; line && *line;) {
            char *end = strchrnul(line, '\n');
            const char *p = old;
            while (*p && (strncmp(p, line, end - line) || (p[end - line] && p[end - line] != '\n'))) p = *(p = strchrnul(p, '\n')) ? p + 1 : p;
            if (!*p) printf("  %.*s\n", (int)(end - line), line);
            line = *end ? end + 1 : end;
        }
    }
    free(*before);
    *before = text;
}
static int by_name(const struct dirent **a, const struct dirent **b) { return strcmp((*a)->d_name, (*b)->d_name); }
static void show_folder(const char *path, char **before) {
    char *text = NULL;
    size_t size;
    struct dirent **names;
    FILE *f = open_memstream(&text, &size);
    int count = scandir(path, &names, NULL, by_name);
    for (int i = 0; i < count; i++)
        if (names[i]->d_name[0] != '.') fprintf(f, " %s", names[i]->d_name);
    fclose(f);
    if (!*before || strcmp(text, *before)) say("folder %s:%s", path, text);
    free(*before);
    *before = text;
}
static void show_files(void) {
    static const char *const files[] = {"/mnt/app/setting.ini", "/tmp/wlan_start_ap.sh", "/tmp/wlan_start_sta.sh", "/tmp/hostapd.conf", "/tmp/udhcpd.conf",
                                        "/tmp/wpa_supplicant.conf", "/tmp/resolv.conf", "/tmp/root_pw_set.sh"};
    static char *before[8], *folders[2];
    for (int i = 0; i < 8; i++) show_file(files[i], &before[i]);
    show_folder("/mnt/extsd/DCIM/100HDZRO", &folders[0]);
    show_folder("/mnt/extsd", &folders[1]);
}

// ------------------------------------------------------------------ the stories

static void sparse(const char *path, long size) {
    int fd = open(path, O_WRONLY | O_CREAT, 0666);
    if (fd < 0 || ftruncate(fd, size)) abort();
    close(fd);
}
static void fill_card(void) {
    char path[100];
    mkdir("/mnt/extsd/DCIM", 0777), mkdir("/mnt/extsd/DCIM/100HDZRO", 0777), mkdir("/mnt/extsd/ELRS", 0777);
    static const char folder[] = "DCIM/100HDZRO";
    for (int i = next(3) ? next(20) : 0; i > 0; i--) {
        static const char *const kinds[] = {"ts", "mp4", "ts", "mp4", "txt", "jpg"};
        const char *kind = kinds[next(6)];
        const char *hot = next(4) ? "" : "hot_";
        snprintf(path, sizeof(path), "/mnt/extsd/%s/%shdz_%03d.%s", folder, hot, 1 + next(200), kind);
        if (!strcmp(kind, "jpg")) copy(ICON, path);
        else sparse(path, next(4) ? (6 + next(3000)) * 1000000L : 1000);
        if (next(2)) {
            char picture[100];
            strcpy(picture, path);
            strcpy(strrchr(picture, '.'), ".jpg");
            copy(ICON, picture);
        }
        if (!next(3)) {
            strcat(path, ".star.txt");
            write_file(path, next(2) ? "0:05\n1:01\n" : "00:01\n00:02\n00:03\n00:04\n00:05\n00:06\n00:07\n00:08\n00:09\n00:30\n01:00\n01:05\n");
            path[strlen(path) - 9] = 0;
        }
        if (!next(3)) {
            strcpy(strrchr(path, '.'), ".srt");
            write_file(path, "1\n");
        }
    }
    static const char *const firmware[] = {"HDZERO_GOGGLE-1.2.bin", "HDZERO_GOGGLE2-9.9.bin", "HDZERO_GOGGLE2-9.10.zip", "HDZERO_BOXPRO-1.0.bin", "HDZERO_BOXPRO-1.1.bin",
                                           "HDZERO_TX-1.0.zip", "HDZERO_TX_5.bin", "._HDZERO_TX_5.bin", "note.txt", "ELRS/firmware.bin", "ELRS/bootloader.bin", "ELRS/partitions.bin"};
    for (unsigned i = 0; i < sizeof(firmware) / sizeof(*firmware); i++)
        if (next(2)) {
            snprintf(path, sizeof(path), "/mnt/extsd/%s", firmware[i]);
            sparse(path, 1 + next(20000));
        }
    if (next(2)) write_file("/mnt/extsd/dvr_playback_volume_test.wav", "RIFF");
    if (!next(4)) write_file("/tmp/wr_reg", "1 2 3\n0 a ff\n"), write_file("/tmp/rd_reg", "1 2\n");
    if (next(3)) write_file("/mnt/app/version", next(2) ? "0.0.1-abc\n" : "1.0.0-rc1-abcdef\n");
}

static bool old_keys;
static void vary_settings(void) {
    setting_t *s = &g_setting;
    *s = g_setting_defaults;
    s->wifi.web = !old_keys; // There was none before the redesign.
#define PICK(field, below) \
    if (next(2)) s->field = next(below)
    PICK(scan.channel, 12) + 1;
    PICK(scan.analog_channel, 48) + 1;
    PICK(fans.top_speed, 6);
    PICK(fans.auto_mode, 2);
    PICK(fans.left_speed, 10);
    PICK(fans.right_speed, 10);
    PICK(autoscan.status, 3);
    PICK(autoscan.source, 5);
    PICK(autoscan.load_from_boot, 2);
    PICK(power.voltage, 1000) + 2800;
    PICK(power.warning_voltage_gradual, 700) + 3500;
    PICK(power.display_voltage, 2);
    PICK(power.warning_type, 4);
    PICK(power.cell_count_mode, 2);
    PICK(power.cell_count, 5) + 2;
    PICK(power.osd_display_mode, 2);
    PICK(power.power_ana, 2);
    PICK(power.calibration_offset, 50);
    PICK(source.analog_module, 2);
    PICK(source.analog_format, 2);
    PICK(source.analog_auto, 2);
    PICK(source.analog_ratio, 2);
    PICK(source.hdzero_band, 2);
    PICK(source.hdzero_bw, 2);
    PICK(source.analog_channel, 48) + 1;
    PICK(record.mode_manual, 2);
    PICK(record.format_ts, 2);
    PICK(record.bitrate_scale, 5);
    PICK(record.osd, 2);
    PICK(record.osd_subtitles, 2);
    PICK(record.audio, 2);
    PICK(record.audio_source, 3);
    PICK(record.dvr_audio_volume, 32);
    PICK(record.live_audio_volume, 32);
    PICK(record.mic_gain, 8);
    PICK(record.linein_gain, 8);
    PICK(record.naming, 3);
    PICK(record.rc_mode, 2);
    PICK(record.vbr_quality, 14);
    PICK(record.vbr_max_qp, 53);
    PICK(record.stop_delay_seconds, 10);
    PICK(record.rolling, 2);
    PICK(image.oled, 13);
    PICK(image.auto_off, 5);
    PICK(image.hdzero.brightness, 79);
    PICK(image.hdzero.saturation, 48);
    PICK(image.hdzero.contrast, 48);
    PICK(image.analog.brightness, 79);
    PICK(image.analog.saturation, 48);
    PICK(image.analog.contrast, 48);
    PICK(ht.enable, 2);
    PICK(ht.max_angle, 361);
    PICK(ht.alarm_state, 3);
    PICK(ht.alarm_angle, 90);
    PICK(ht.alarm_delay, 10);
    PICK(ht.alarm_pattern, 3);
    PICK(ht.alarm_on_arm, 2);
    PICK(ht.alarm_on_video, 2);
    PICK(elrs.enable, 2);
    PICK(elrs.vtx_send_enable, 2);
    PICK(elrs.auto_send_vtx, 2);
    PICK(elrs.vtx_sent_osd, 3);
    PICK(elrs.vtx_sent_style, 2);
    PICK(wifi.enable, 2);
    PICK(wifi.mode, 2);
    PICK(wifi.dhcp, 2);
    PICK(wifi.rf_channel, 14) + 1;
    PICK(wifi.ssh, 2);
    strcpy(s->wifi.dns, "9.9.9.9"); // Not the same as the gateway.
    if (next(2)) strcpy(s->wifi.passwd[0], "it's a $ecret"), strcpy(s->wifi.passwd[1], "other \"one\""), strcpy(s->wifi.root_pw, "root'pw");
    PICK(osd.orbit, 3);
    PICK(osd.embedded_mode, 2);
    PICK(osd.startup_visibility, 3);
    PICK(osd.is_visible, 2);
    for (int i = 0; i < OSD_GOGGLE_NUM; i++) PICK(osd.element[i].show, 2);
    PICK(clock.format, 2);
    if (next(2)) s->clock.year = 2020 + next(30), s->clock.month = 1 + next(12), s->clock.day = 1 + next(28), s->clock.hour = next(24), s->clock.min = next(60), s->clock.sec = next(60);
    PICK(inputs.roller, 4);
    PICK(inputs.left_click, 12);
    PICK(inputs.left_press, 12);
    PICK(inputs.right_click, 12);
    PICK(inputs.right_press, 12);
    PICK(inputs.right_double_click, 12);
    PICK(ease.no_dial, 2);
    PICK(storage.logging, 2);
    PICK(storage.selftest, 2);
    if (!next(4)) s->language.lang = next(3);
    PICK(analog_rssi.calib_min, 500);
    PICK(analog_rssi.calib_max, 600) + 600;
#ifndef HDZGOGGLE
    PICK(source.hdzero_bw, 3);
    PICK(autoscan.source, 6);
    PICK(source.auto_protocol_detect, 2);
    PICK(source.analog_scan_band, 6);
    PICK(source.scan_mode_initial, 3);
#endif
#ifdef HDZBOXPRO
    PICK(has_all_features, 2);
#endif
}

static int rounds;
static void one_round(long ms) {
    pthread_mutex_lock(&lvgl_mutex);
    if (go_on && !next(3)) {
        void (*const f)(uintptr_t) = go_on;
        go_on = NULL;
        world.defers = false;
        f(go_on_with);
    }
    main_menu_update();
    statubar_update();
    ims_update();
    ui_osd_element_pos_update();
    lv_timer_handler();
    source_status_timer();
    pthread_mutex_unlock(&lvgl_mutex);
    if (plays) {
        static media_info_t info;
        clip_time += ms;
        info = (media_info_t){clip_time > 70000 ? -2 : clip_time, 70000};
        clip.notify(&info);
    }
    wait_until(now + ms * 1000);
    rounds++;
}

// Until nothing else takes the dial: the recorder, or the notice.
static void wait_for_menu(void) {
    for (one_round(20); dvr_input_blocked() || fw_notice_popup_active(); one_round(20))
        if (!dvr_input_blocked()) btn_click();
}

// ---------------------------------------------- the keys of the menu before this one

// Before the menu was redesigned, a second click confirmed something serious, and
// Firmware had its rows in another order and a dialog for the file. With this, each
// story does the same as before: a press that asked for something then gets the
// presses that ask for it now. expected/behavior-* is what they did.
static bool old_keys;
static void changed(const char *what) { say("changed on purpose: %s", what); }

static void press(int k) {
    switch (k) {
    case 0: roller_up(); break;
    case 1: roller_down(); break;
    case 2: btn_click(); break;
    case 3: btn_press(); break;
    default: rbtn_click(k == 4 ? RIGHT_CLICK : k == 5 ? RIGHT_LONG_PRESS : RIGHT_DOUBLE_CLICK);
    }
}

static int old_state(void) {
    // Its dropdowns did not have a state of their own.
    return g_app_state == APP_STATE_SUBMENU_ITEM_FOCUSED && submenu_is("Clock") ? APP_STATE_SUBMENU : g_app_state;
}

// The page Firmware as it was. The names are those of its rows.
enum { VERSION, RESET, VTX, GOGGLE, ESP, LEAVE };
static struct {
    bool open, asks_for_reset;
    int row;
    // The dialog: for which row it is, its own row, and the file.
    int device, dialog_row, files, file[2];
    bool chooses;
} old;
#ifdef HDZBOXPRO
static int old_rows(int *rows) {
    const int all[] = {VERSION, RESET, GOGGLE, ESP, LEAVE}, few[] = {VERSION, RESET, GOGGLE, LEAVE};
    const int count = g_setting.has_all_features ? 5 : 4;
    memcpy(rows, count == 5 ? all : few, count * sizeof(int));
    return count;
}
static int new_row(int row) {
    const bool all = g_setting.has_all_features;
    return row == VERSION ? 0 : row == GOGGLE ? 1 : row == ESP ? 2 : row == RESET ? 2 + all : 3 + all;
}
#define FILES "HDZERO_BOXPRO"
#else
static int old_rows(int *rows) {
    for (int i = 0; i < 6; i++) rows[i] = i;
    return 6;
}
static int new_row(int row) { return (int[]){0, 4, 2, 1, 3, 5}[row]; }
#ifdef HDZGOGGLE2
#define FILES "HDZERO_GOGGLE2"
#else
#define FILES "HDZERO_GOGGLE"
#endif
#endif
static int count_files(const char *with) {
    int count = 0;
    DIR *dir = opendir("/mnt/extsd");
    for (struct dirent *e; dir && (e = readdir(dir));) count += e->d_type == DT_REG && e->d_name[0] != '.' && strstr(e->d_name, with);
    if (dir) closedir(dir);
    return count;
}
static void yes(void) {
    if (submenu_question() == 2) press(0), press(2);
}
static void press_on_firmware(int k) {
    int rows[6];
    const int count = old_rows(rows);
    int *file = &old.file[old.device == VTX];
    // Its results were only texts on the page.
    if (submenu_question() == 1) press(2);
    if (k > 3) return;
    if (old.open && k < 3) {
        const int files = old.files; // It did not look again.
        if (k < 2 && old.chooses) {
            *file += k ? -(*file > 0) : *file < files - 1;
        } else if (k < 2) {
            old.dialog_row = (old.dialog_row + (k ? 2 : 1)) % 3;
        } else if (old.dialog_row == 0) {
            old.chooses = !old.chooses && files > 1;
        } else if (old.dialog_row == 2 || files) {
            old.open = false;
            if (old.dialog_row == 1) {
                press(2);
                if (files > 1) {
                    for (int i = 0; i < files; i++) press(1);
                    for (int i = 0; i < *file; i++) press(0);
                    press(2);
                }
                yes();
            }
        }
        return;
    }
    if (k < 2) {
        if (old.asks_for_reset) press(3);
        old.asks_for_reset = false;
        old.row = (old.row + (k ? count - 1 : 1)) % count;
        while (g_app_state == APP_STATE_SUBMENU && submenu_row() != new_row(rows[old.row])) press(0);
    } else if (k == 2 && rows[old.row] == RESET && !old.asks_for_reset) {
        old.asks_for_reset = true;
        press(2);
    } else if (k == 2 && (rows[old.row] == VTX || rows[old.row] == GOGGLE)) {
        old.device = rows[old.row];
        file = &old.file[old.device == VTX];
        const int files = old.files = count_files(old.device == VTX ? "HDZERO_TX" : FILES);
        if (*file >= files) *file = 0;
        old.open = true, old.chooses = false, old.dialog_row = 0;
    } else if (k == 2) {
        old.asks_for_reset = false;
        if (submenu_question()) yes();
        else press(2), yes();
    } else {
        old.open = old.asks_for_reset = false, old.row = 0;
        if (submenu_question()) press(3);
        press(3);
    }
}

static void press_as_before(int k) {
    static bool has_cleared; // Then the next press did it again, without a question.
    static bool has_pattern; // On the display, from the row for it on Source.
    if (submenu_is("Source")) has_pattern |= g_setting.storage.selftest && k == 2 && submenu_row() == submenu_row_count() - 2;
    else if (g_app_state == APP_STATE_MAINMENU) has_pattern = false;
    if (has_pattern && g_app_state == APP_STATE_VIDEO && k == 3) changed("the test pattern of Source ends when the menu opens again");
    const bool on_page = g_app_state == APP_STATE_SUBMENU || g_app_state == APP_STATE_SUBMENU_ITEM_FOCUSED || g_app_state == APP_STATE_WIFI;
    if (g_app_state == APP_STATE_IMS && k == 4) return; // It did nothing.
    if (!on_page || submenu_row() < 0 && !submenu_is("Playback")) {
        memset(&old, 0, offsetof(__typeof__(old), file));
        return press(k);
    }
    if (submenu_is("Firmware")) return press_on_firmware(k);
    const bool on_playback = submenu_is("Playback");
    const bool has_own = on_playback || submenu_is("ELRS") || submenu_is("WiFi Module");
    if (k == 4 && !has_own) return; // It did nothing.
    if (!submenu_is("Storage") || k == 3 || k < 2) has_cleared = false;
    if (has_cleared && k == 2 && !submenu_question()) return press(2), yes();
    if (submenu_is("Storage") && k == 2 && submenu_question() == 2) has_cleared = submenu_row() == 3;
    if (submenu_question()) {
        if (k > 3 && !on_playback) return;
        if (submenu_question() == 2 && k == 2) press(0);
        if (submenu_question() == 2 && k < 2) {
            press(3);
            if (on_playback) return;
        }
        if (k == 3) press(3);
    } else if (g_app_state == APP_STATE_SUBMENU_ITEM_FOCUSED && k == 3) {
        if (submenu_is("Input")) changed("holding the dial cancels a change on Input, and saves nothing");
        if (submenu_is("Input") || submenu_is("Clock")) press(3);
    }
    press(k);
    // Only the first part of WiFi had "Back".
    if (k < 2 && submenu_is("WiFi Module") && submenu_row_count() != 7 && submenu_row() && submenu_row() == submenu_row_count() - 1) press(k);
    // And there was no row for the web page. It is the only part with six.
    if (k < 2 && submenu_is("WiFi Module") && submenu_row_count() == 6 && submenu_row() == 3) press(k);
}

static bool stays; // On the page that this story is about.
static void key(void) {
    static const char *const names[] = {"up", "down", "click", "hold", "right", "right hold", "right twice"};
    static const uint8_t likely[] = {0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 3, 4, 5, 6};
    static int again, last;
    // Turning the dial takes many steps to get far.
    int k = again > 0 ? last : likely[next(sizeof(likely))];
    if (again > 0) again--;
    else if (k < 2 && !next(6)) again = next(25);
    else if (k == 2 && !next(3)) again = 1 + next(2); // Yes, I am sure.
    const int state = old_keys ? old_state() : g_app_state;
    if (g_app_state == APP_STATE_VIDEO && next(2)) k = 3, again = 0; // Video is not what this is about.
    if (state == APP_STATE_SUBMENU && k == 3 && next(3)) k = 2; // Stay on a page for some time.
    if (stays) {
        // Go to any row and click it, once or a few times.
        static int turns, clicks;
        if (turns + clicks == 0) k = next(2), turns = next(8), clicks = 1 + next(3);
        else k = last < 2 ? last : 0;
        if (turns > 0) turns--;
        else k = 2, clicks -= clicks > 0;
        if (!next(25)) k = 3 + next(4);
        if (g_app_state == APP_STATE_MAINMENU) k = 2;
        if (g_app_state == APP_STATE_VIDEO) k = 3;
    }
    last = k;
    say("-- %s, state %d at %ld ms", names[k], state, now / 1000);
    if (old_keys) press_as_before(k);
    else press(k);
}

static void crashed(int signal) {
    void *stack[30];
    fflush(stdout);
    printf("\nsignal %d\n", signal);
    fflush(stdout);
    backtrace_symbols_fd(stack, backtrace(stack, 30), 1);
    _exit(1);
}

// As the app does at its start.
static void *scan_at_start(void *data) {
    for (;;) {
        pthread_mutex_lock(&lvgl_mutex);
        main_menu_show(true);
        app_state_push(APP_STATE_SUBMENU);
        submenu_enter();
        pthread_mutex_unlock(&lvgl_mutex);
        if (g_autoscan_exit) break;
        sleep(5);
        if (g_autoscan_exit) break;
    }
    return NULL;
}

// The threads of the app that call the menu.
static void *watch(void *data) {
    bool was_there = world.card_mounted;
    for (int round = 0;; round++) {
        usleep(102000);
        fans_auto_ctrl();
        if (round < 20 || round % 3) continue;
        if (round == 21 && sdcard_ready_cb) sdcard_ready_cb();
        if (!page_storage_was_sd_repair_invoked() || page_storage_is_sd_repair_active() || page_storage_is_sd_format_active()) continue;
        if (world.card_mounted && !was_there) page_storage_init_auto_sd_repair();
        was_there = world.card_mounted;
    }
}

static const char *check; // What to check instead of stories: "ways", "looks", "card" or "browser".
static void start(int number);
static void calm_world(bool has_all);
static void ways(int page);
static void looks(int language);
static void from_card(void);
static void browser(void);
static void wait_ms(int ms);
static void story(int number) {
    start(number);
    vary_settings();
    if (check) {
        g_setting = g_setting_defaults;
        if (check[0] != 'b') g_setting.wifi.web = true; // So that there is more to look at.
        g_setting.elrs.enable = true;
        g_setting.language.lang = check[0] == 'l' ? (number - 1) / 2 % LANG_END : 0;
        g_setting.storage.selftest = number % 2;
        if (check[0] == 'c') write_file("/mnt/extsd/develop.sh", "#!/bin/sh\n");
        calm_world(number % 2 || check[0] == 'c');
        language_init();
    }
    lv_init();
    style_init();
    lvgl_init_porting();
    lv_timer_set_period(_lv_disp_get_refr_timer(lv_disp_get_default()), 2000000000); // One frame for each step.
#ifdef HDZBOXPRO
    const lv_font_t *font = &lv_font_montserrat_16;
#else
    const lv_font_t *font = &lv_font_montserrat_26;
#endif
    lv_disp_t *disp = lv_disp_get_default();
    lv_disp_set_theme(disp, lv_theme_default_init(disp, lv_color_white(), lv_color_white(), false, font));
    lv_obj_set_style_bg_color(lv_scr_act(), lv_color_make(64, 64, 64), 0);
    main_menu_init();
    statusbar_init();
    lv_timer_handler();
    ims_init();
    ui_osd_element_pos_init();
    g_bootup_sdcard_state = sdcard_mounted();
    pthread_t id;
    pthread_create(&id, NULL, thread_version, NULL);
    pthread_create(&id, NULL, watch, NULL);
    g_init_done = 1;
    if (check) {
        wait_ms(1500), wait_for_menu();
        if (check[0] == 'l') looks(g_setting.language.lang);
        else if (check[0] == 'c') from_card();
        else if (check[0] == 'b') browser();
        else ways(number - 1);
        if (menu_selected() < 0) say("WRONG: no page");
        fflush(stdout);
        return;
    }
    say("start");
    show_changes();
    show_files();
    fflush(stdout);
    // Few of the first stories get far on the largest pages, so there are more for
    // these: Scan Now, WiFi Module and Firmware. And for a scan at the start.
    static const int pages[] = {0, 10, 14, 0};
    stays = number > 128;
    const unsigned beginning = stays ? 2 * (number % 4 < 3) : next(8);
    if (stays) world.quiet = !next(4), wait_for_menu();
    if (!beginning) {
        g_autoscan_exit = false;
        page_scannow_set_boot_scan_mode(next(3));
        pthread_create(&id, NULL, scan_at_start, NULL);
    } else if (beginning > 1) {
        // Go to a page, so that all of them have the same chance.
        for (int i = stays ? pages[number % 4] : number % 21; i > 0; i--) {
            roller_up(), one_round(20);
            if (stays) wait_for_menu();
        }
        btn_click();
    }
    for (int i = 0; i < 120; i++) {
        for (int j = next(3); j >= 0; j--) one_round(next(3) ? next(200) : next(3000));
        show_files();
        show_changes();
        fflush(stdout);
        vary_world(false);
        key();
        // In each story, too.
        if (menu_pages_open() < 0 || menu_pages_open() > 1) say("WRONG: %d pages are open", menu_pages_open());
        if (main_menu_is_shown() && g_app_state == APP_STATE_MAINMENU && !menu_list_is_shown()) say("WRONG: the list is not shown");
    }
    say("end, %d rounds", rounds);
    fflush(stdout);
}

static bool put_text(const char *path, const char *text) {
    const int fd = open(path, O_WRONLY);
    const bool ok = fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text);
    if (fd >= 0) close(fd);
    return ok;
}

// ------------------------------------------------- each way out of each page, twice

// The same healthy goggles each time, or some without anything.
static void calm_world(bool has_all) {
    memset(&world, 0, sizeof(world));
    memset(&g_source_info, 0, sizeof(g_source_info));
    world.card = world.card_mounted = world.clock_battery = world.backpack = world.quiet = has_all;
    world.free = has_all ? 51200 : 0;
    world.voltage = has_all ? 81 : 0;
    world.low = !has_all;
    world.signals = has_all ? 25 : 0;
    g_sdcard_enable = g_sdcard_ready = has_all;
    g_source_info.hdmi_in_status = g_source_info.av_in_status = g_source_info.av_bay_status = has_all;
    g_battery.type = 2;
    g_battery.voltage = has_all ? 8100 : 0;
}

static void start(int number) {
    signal(SIGSEGV, crashed), signal(SIGABRT, crashed), signal(SIGBUS, crashed), signal(SIGALRM, crashed);
    state = number * 2654435761u;
    sem_init(&back, 0, 0);
    vary_world(true);
    fill_card();
}

static void wait_ms(int ms) {
    for (int i = 0; i < ms; i += 20) one_round(20);
}

// Whether there is such a page. Goggles 1 have fewer.
static bool go_to_page(int page) {
    for (int i = 0; i < 40 && menu_selected() != page; i++) roller_up(), one_round(20);
    return menu_selected() == page;
}

static void by_back(void) {
    // Not from a list of results or a chart, where the dial does something else.
    for (int i = 0; i < 40 && submenu_row() != submenu_row_count() - 1; i++) roller_up(), one_round(20);
    if (submenu_row_count() == 0) btn_press();
    else btn_click();
    // WiFi and Playback have no "Back" that the menu knows about.
    if (g_app_state != APP_STATE_MAINMENU) btn_press();
}
static void by_right_button(void) {
    rbtn_click(RIGHT_CLICK);
    // It has another use on ELRS, WiFi and Playback.
    if (submenu_is("ELRS") || submenu_is("WiFi Module") || submenu_is("Playback")) btn_press();
}
static void by_holding(void) { btn_press(); }
// As sleep.rs does it.
static void by_sleep(void) {
    const app_state_t before = g_app_state;
    g_app_state = APP_STATE_SLEEP;
    wait_ms(200);
    g_app_state = before;
    if (before == APP_STATE_SUBMENU) submenu_exit();
    else btn_press();
}
// The radio changes the source while the pilot is on a page, who then opens the menu.
static const char *trouble;
static void new_source(void) {
    pthread_mutex_lock(&lvgl_mutex);
    leave_menu("radio", 0);
    pthread_mutex_unlock(&lvgl_mutex);
    if (plays) trouble = "a clip still covers the video";
}
static void open_menu(void) {
    pthread_mutex_lock(&lvgl_mutex);
    app_switch_to_menu();
    pthread_mutex_unlock(&lvgl_mutex);
}
static void by_new_source(void) {
    new_source();
    wait_ms(200);
    open_menu();
}
static void by_new_source_and_start_bar(void) {
    new_source();
    progress_bar.start = 1;
    wait_ms(500);
    progress_bar.start = 0;
    wait_ms(300);
    open_menu();
}
static void in_a_change(void) {
    // Whatever the first press does, nothing stays open.
    btn_click(), wait_ms(100);
    if (g_app_state == APP_STATE_MAINMENU) return; // Focus Chart, where a press goes back.
    roller_up(), wait_ms(100);
    if (g_app_state == APP_STATE_VIDEO || g_app_state == APP_STATE_IMS) open_menu();
    for (int i = 0; i < 6 && g_app_state != APP_STATE_MAINMENU; i++) btn_press(), wait_ms(100);
}
static void with_a_new_source_in_a_change(void) {
    btn_click(), wait_ms(100);
    by_new_source();
}

static void ways(int page) {
    static const struct { const char *name; void (*leave)(void); } all[] = {
        {"Back", by_back}, {"the right button", by_right_button}, {"holding the dial", by_holding}, {"sleep", by_sleep},
        {"another source", by_new_source}, {"another source with a progress bar", by_new_source_and_start_bar},
        {"holding the dial in a change", in_a_change}, {"another source in a change", with_a_new_source_in_a_change},
    };
    if (!go_to_page(page)) return;
    for (unsigned way = 0; way < sizeof(all) / sizeof(*all); way++)
        for (int time = 1; time <= 2; time++) {
            const int left = menu_pages_left();
            trouble = NULL;
            btn_click();
            // Goggles 1 scan at once, and are back in the list if they find nothing.
            const bool is_back = menu_pages_left() == left + 1;
            const bool was_open = is_back || (menu_pages_open() == 1 && !menu_list_is_shown());
            wait_ms(300);
            if (!is_back) all[way].leave();
            wait_ms(300);
            const char *wrong = !was_open ? "it did not open" : g_app_state != APP_STATE_MAINMENU ? "the state is not that of the menu"
                : !main_menu_is_shown() || !menu_list_is_shown() ? "the list is not shown" : menu_selected() != page ? "another page is selected"
                : submenu_question() ? "a question is left" : menu_pages_open() ? "it is still open" : menu_pages_left() != left + 1 ? "leave did not run once" : plays ? "a clip still plays" : trouble;
            if (wrong) say("WRONG: page %d, %s, time %d: %s (state %d, left %d times)", page, all[way].name, time, wrong, g_app_state, menu_pages_left() - left);
        }
}

// ------------------------------------------- Storage, while the app runs from the card

// A log can be written then. What would take the card away cannot be used, and
// nothing can during a self-test, which has a log of its own.
static void from_card(void) {
    for (int page = 0; page < 21 && !submenu_is("Storage"); page++) {
        if (g_app_state != APP_STATE_MAINMENU) btn_press(), wait_ms(100);
        if (go_to_page(page) && page != 0) btn_click(), wait_ms(300);
    }
    if (!submenu_is("Storage")) return say("WRONG: there is no page Storage");
    const bool can_log = !g_setting.storage.selftest;
    bool has_logging = false;
    for (int step = 0; step < 6; step++) {
        const int row = submenu_row();
        if (row == 0 && !has_logging) {
            has_logging = true;
            for (int time = 1; time <= 2; time++) {
                const bool before = g_setting.storage.logging;
                btn_click(), wait_ms(100);
                if (g_setting.storage.logging == before) say("WRONG: Logging does not change");
            }
        } else if (row > 0 && row < 4) say("WRONG: row %d can be used", row);
        roller_up(), wait_ms(100);
    }
    if (has_logging != can_log) say("WRONG: Logging can%s be used, self-test %d", has_logging ? "" : "not", !can_log);
}

// ------------------------------------------- the recordings in a browser

static bool file_has(const char *path, const char *text) {
    char all[8192];
    FILE *f = fopen(path, "r");
    if (!f) return false;
    all[fread(all, 1, sizeof(all) - 1, f)] = 0;
    fclose(f);
    return strstr(all, text);
}

// Only what the pilot chose starts the web page, and a restart does not change it.
static void browser_is(bool on, const char *when) {
    static const char *const scripts[] = {"/tmp/wlan_start_ap.sh", "/tmp/wlan_start_sta.sh"};
    for (int i = 0; i < 2; i++) {
        // There are none until the settings are used.
        if (!file_has(scripts[i], "rtspLive") && strcmp(when, "by default")) say("WRONG: %s, %s does not start the live stream", when, scripts[i]);
        if (file_has(scripts[i], " web ") != on) say("WRONG: %s, %s %s the web page", when, scripts[i], on ? "does not start" : "starts");
    }
    settings_load();
    if (g_setting.wifi.web != on) say("WRONG: %s, it is %s after a restart", when, on ? "off" : "on");
}

static void browser(void) {
    browser_is(false, "by default");
    for (int page = 0; page < 21 && !submenu_is("WiFi Module"); page++) {
        if (g_app_state != APP_STATE_MAINMENU) btn_press(), wait_ms(100);
        if (go_to_page(page) && page != 0) btn_click(), wait_ms(300);
    }
    if (!submenu_is("WiFi Module")) return say("WRONG: there is no page WiFi Module");
    btn_click(), wait_ms(100), btn_click(), wait_ms(100); // From Basic to System.
    for (int on = 1; on >= 0; on--) {
        for (int i = 0; i < 9 && submenu_row() != 3; i++) roller_up(), wait_ms(100);
        btn_click(), wait_ms(100);
        if (!on) browser_is(true, "before Apply");
        roller_up(), wait_ms(100), btn_click(), wait_ms(100);
        if (submenu_question() != 2) return say("WRONG: Apply asks nothing");
        yes(), wait_ms(2500);
        browser_is(on, on ? "turned on" : "turned off");
    }
    btn_press(), wait_ms(300);
}

// ------------------------------------------- one amber thing, large text, nothing cut

static const char *place; // For the messages.
static int wrongs;
#define WRONG(format, ...) (wrongs++ < 40 ? say("WRONG: %s: " format, place, ##__VA_ARGS__) : (void)0)
static const uint32_t AMBER = 0xffb000;

static bool is_amber(lv_color_t c, lv_opa_t opa) { return opa > LV_OPA_TRANSP && (c.full & 0xffffff) == AMBER; }
static bool intersects(const lv_area_t *a, const lv_area_t *b) { return a->x1 <= b->x2 && b->x1 <= a->x2 && a->y1 <= b->y2 && b->y1 <= a->y2; }
static bool contains(const lv_area_t *a, const lv_area_t *b) { return a->x1 <= b->x1 && a->y1 <= b->y1 && a->x2 >= b->x2 && a->y2 >= b->y2; }

static struct { lv_obj_t *label; lv_area_t text; } labels[400];
static int label_count;
static lv_obj_t *amber[20];
static int amber_count;

static void check_label(lv_obj_t *o) {
    const char *text = lv_label_get_text(o);
    if (!*text || lv_obj_get_style_text_opa(o, 0) == 0) return;
    const lv_font_t *font = lv_obj_get_style_text_font(o, 0);
    const char *name = name_of(font);
    const char *digits = name + strlen(name);
    while (digits > name && digits[-1] >= '0' && digits[-1] <= '9') digits--;
#ifdef HDZBOXPRO
    const int least = 17; // Two thirds of 26.
#else
    const int least = 26;
#endif
    if (atoi(digits) < least) WRONG("\"%s\" has the font %s", text, name);
    if (is_amber(lv_obj_get_style_text_color(o, 0), 255)) WRONG("\"%s\" is amber", text);
    // LVGL draws an empty box for a letter that no font has.
    for (uint32_t i = 0, letter; (letter = _lv_txt_encoded_next(text, &i));) {
        lv_font_glyph_dsc_t glyph;
        if (letter >= ' ' && (!lv_font_get_glyph_dsc(font, &glyph, letter, 0) || !glyph.resolved_font || glyph.is_placeholder))
            WRONG("\"%s\" needs U+%04X, which %s does not have", text, letter, name);
    }
    lv_area_t box;
    lv_obj_get_content_coords(o, &box);
    const lv_label_long_mode_t mode = lv_label_get_long_mode(o);
    lv_point_t size;
    lv_txt_get_size(&size, text, font, lv_obj_get_style_text_letter_space(o, 0), lv_obj_get_style_text_line_space(o, 0),
                    mode == LV_LABEL_LONG_WRAP ? lv_area_get_width(&box) : LV_COORD_MAX, LV_TEXT_FLAG_NONE);
    if (size.x > lv_area_get_width(&box) || size.y > lv_area_get_height(&box))
        WRONG("\"%s\" needs %dx%d and has %dx%d", text, size.x, size.y, lv_area_get_width(&box), lv_area_get_height(&box));
    // Each box that it is in, up to the display.
    for (lv_obj_t *in = lv_obj_get_parent(o); in; in = lv_obj_get_parent(in)) {
        // What is typed scrolls in its field.
        if (contains(&in->coords, &box) || lv_obj_check_type(in, &lv_textarea_class)) continue;
        WRONG("\"%s\" at %d,%d to %d,%d leaves its box %d,%d to %d,%d", text, box.x1, box.y1, box.x2, box.y2, in->coords.x1, in->coords.y1, in->coords.x2, in->coords.y2);
        break;
    }
    if (label_count < 400) {
        // What is written, and not the box, which can be much wider.
        const lv_text_align_t align = lv_obj_get_style_text_align(o, 0);
        const int rest = lv_area_get_width(&box) - size.x;
        box.x1 += align == LV_TEXT_ALIGN_CENTER ? rest / 2 : align == LV_TEXT_ALIGN_RIGHT ? rest : 0;
        box.x2 = box.x1 + size.x - 1;
        box.y2 = box.y1 + size.y - 1;
        for (int i = 0; i < label_count; i++)
            if (lv_obj_get_parent(labels[i].label) == lv_obj_get_parent(o) && intersects(&labels[i].text, &box))
                WRONG("\"%s\" is on top of \"%s\"", text, lv_label_get_text(labels[i].label));
        labels[label_count].label = o;
        labels[label_count++].text = box;
    }
}

static void check_object(lv_obj_t *o) {
    if (lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) return;
    // The video covers the status bar while the menu is not there.
    if (lv_obj_get_parent(o) == lv_scr_act() && lv_obj_get_child_cnt(o) && !main_menu_is_shown() && o->coords.y1 < 100 && lv_obj_check_type(lv_obj_get_child(o, 0), &lv_label_class)) return;
    const lv_obj_class_t *class = lv_obj_get_class(o);
    bool has_amber = is_amber(lv_obj_get_style_bg_color(o, 0), lv_obj_get_style_bg_opa(o, 0));
    if (class == &lv_slider_class || class == &lv_bar_class)
        for (int i = 0; i < 2; i++) {
            const lv_part_t part = i ? LV_PART_KNOB : LV_PART_INDICATOR;
            has_amber |= is_amber(lv_obj_get_style_bg_color(o, part), lv_obj_get_style_bg_opa(o, part));
        }
    if (lv_obj_get_style_border_width(o, 0) && is_amber(lv_obj_get_style_border_color(o, 0), lv_obj_get_style_border_opa(o, 0))) has_amber = true;
    if (lv_obj_has_class(o, &lv_btnmatrix_class))
        for (int i = 0; i < ((lv_btnmatrix_t *)o)->btn_cnt; i++) has_amber |= lv_btnmatrix_has_btn_ctrl(o, i, LV_BTNMATRIX_CTRL_CHECKED);
    if (has_amber && amber_count < 20) amber[amber_count++] = o;
    if (class == &lv_label_class) check_label(o);
    for (unsigned i = 0; i < lv_obj_get_child_cnt(o); i++) check_object(lv_obj_get_child(o, i));
}

// With SHOTS=folder, a picture of each step, to look at.
static int shots = -1;
static void take_shot(int width, int height) {
    char name[200];
    snprintf(name, sizeof(name), "%s.ppm", place);
    for (char *c = name; *c; c++)
        if (*c == ' ' || *c == ',') *c = '_';
    FILE *f = fdopen(openat(shots, name, O_WRONLY | O_CREAT | O_TRUNC, 0644), "w");
    if (!f) return;
    fprintf(f, "P6 %d %d 255\n", width, height);
    static uint8_t rgb[DRAW_HOR_RES_FHD * DRAW_VER_RES_FHD][3];
    for (int i = 0; i < width * height; i++) rgb[i][0] = frame[i] >> 16, rgb[i][1] = frame[i] >> 8, rgb[i][2] = frame[i];
    fwrite(rgb, 3, width * height, f);
    fclose(f);
}

static void check_look(void) {
    label_count = amber_count = 0;
    lv_refr_now(NULL);
    check_object(lv_scr_act());
    check_object(lv_layer_top());
    if (amber_count > 1) WRONG("%d things are amber", amber_count);
    // Also what is painted and no object, such as the chart.
    const lv_disp_t *disp = lv_disp_get_default();
    const int width = lv_disp_get_hor_res((lv_disp_t *)disp) - DISP_OVERSCAN, height = lv_disp_get_ver_res((lv_disp_t *)disp) - DISP_OVERSCAN;
    if (shots >= 0) take_shot(width, height);
    int outside = 0;
    for (int i = 0; i < width * height; i++) {
        if ((frame[i] & 0xffffff) != AMBER) continue;
        const lv_area_t at = {i % width, i / width, i % width, i / width};
        // orbit moves the picture by a few pixels.
        lv_area_t box = amber_count ? amber[0]->coords : at;
        box.x1 -= 8, box.y1 -= 8, box.x2 += 8, box.y2 += 8;
        outside += !amber_count || !contains(&box, &at);
    }
    if (outside) WRONG("%d pixels are amber where the dial is not", outside);
}

static void looks(int language) {
    static char text[200];
    place = text;
    for (int page = 0; g_app_state == APP_STATE_MAINMENU && (page == 0 || menu_selected() != 0); page++) {
        snprintf(text, sizeof(text), "language %d, list at %d", language, page);
        wait_ms(120), check_look();
        btn_click();
        const int rows = submenu_row_count() ? submenu_row_count() : 8;
        for (int step = 0; step < rows; step++) {
            snprintf(text, sizeof(text), "language %d, page %d, step %d", language, page, step);
            wait_ms(120), check_look();
            // What the row does: a question, a stepper, another part of the page, the keyboard.
            const int row = submenu_row();
            if (row < 0 || row != submenu_row_count() - 1) {
                snprintf(text, sizeof(text), "language %d, page %d, step %d, pressed", language, page, step);
                btn_click(), wait_ms(1500);
                if (g_app_state != APP_STATE_VIDEO && main_menu_is_shown()) check_look();
                if (submenu_question()) btn_press(), wait_ms(120);
                if (g_app_state == APP_STATE_SUBMENU_ITEM_FOCUSED) btn_press(), wait_ms(120);
                // Whatever else it was: come back.
                if (g_app_state == APP_STATE_OSD_ELEMENT_PREV || g_app_state == APP_STATE_PLAYBACK) btn_press();
                if (submenu_is("WiFi Module") && submenu_row_count() == 0) rbtn_click(RIGHT_CLICK), btn_click(), wait_ms(120);
                if (g_app_state == APP_STATE_USER_INPUT_DISABLED) return;
                if (g_app_state != APP_STATE_SUBMENU && g_app_state != APP_STATE_WIFI) {
                    if (g_app_state != APP_STATE_MAINMENU) app_switch_to_menu();
                    btn_click(), wait_ms(120);
                    for (int i = 0; i < step; i++) roller_up(), one_round(20);
                }
            }
            roller_up();
        }
        for (int i = 0; i < 6 && g_app_state != APP_STATE_MAINMENU; i++) btn_press(), wait_ms(100);
        if (g_app_state != APP_STATE_MAINMENU) app_switch_to_menu();
        go_to_page(page);
        roller_up();
    }
}

// Only root may chroot. Anyone else, as in a nix build, becomes root in a user
// namespace of their own first.
static bool may_chroot(void) {
    char uid[40], gid[40];
    snprintf(uid, sizeof(uid), "0 %d 1", (int)geteuid());
    snprintf(gid, sizeof(gid), "0 %d 1", (int)getegid());
    return geteuid() == 0 || (!syscall(SYS_unshare, 0x10000000 /* CLONE_NEWUSER */) && put_text("/proc/self/setgroups", "deny") &&
                              put_text("/proc/self/uid_map", uid) && put_text("/proc/self/gid_map", gid));
}

int main(int argc, char **argv) {
    old_keys = getenv("OLD_KEYS") != NULL;
    check = getenv("CHECK");
    if (getenv("SHOTS")) shots = open(getenv("SHOTS"), O_RDONLY | O_DIRECTORY);
    const int first = argc > 1 ? atoi(argv[1]) : 1, last = argc > 2 ? atoi(argv[2]) : first;
    if (!may_chroot()) return perror("user namespace"), 1;
    // In memory: the order of names in a folder has to be the same on each computer.
    char root[] = "/dev/shm/uiXXXXXX", command[600];
    if (!mkdtemp(root)) return perror("mkdtemp"), 1;
    snprintf(command, sizeof(command),
             "a=$PWD/../../mkapp/app; cd %s && mkdir -p mnt/app/language mnt/app/resource/OSD/GOGGLE/FHD && cp $a/language/* mnt/app/language/ && "
             "cp $a/resource/OSD/GOGGLE/*.png $a/resource/OSD/GOGGLE/*.jpg mnt/app/resource/OSD/GOGGLE/ && "
             "cp $a/resource/OSD/GOGGLE/FHD/*.png mnt/app/resource/OSD/GOGGLE/FHD/ && "
             "mkdir dev && printf 'known, not random' > dev/urandom", root);
    if (system(command)) return 1;
    int result = 0;
    for (int i = first; i <= last; i++) {
        snprintf(command, sizeof(command), "cd %s && rm -rf tmp mnt/extsd mnt/app/setting.ini mnt/app/version && mkdir -p tmp mnt/extsd", root);
        if (system(command)) return 1;
        printf("== story %d\n", i);
        fflush(stdout);
        pid_t child = fork();
        if (!child) {
            alarm(120);
            if (chroot(root) || chdir("/")) return perror("chroot"), 1;
            story(i);
            extern void __gcov_dump(void) __attribute__((weak));
            if (__gcov_dump) __gcov_dump();
            _exit(0);
        }
        int status;
        waitpid(child, &status, 0);
        if (status) printf("\nit ended with %x\n", status), result = 1;
    }
    fflush(stdout);
    if (getenv("GCOV_PREFIX")) return printf("%s\n", root), 0;
    snprintf(command, sizeof(command), "rm -rf %s", root);
    return system(command) || result;
}
