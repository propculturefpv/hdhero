// What the pilot sees over the video. LVGL is replaced by a list of objects, and
// after each step everything that changed is printed. expected/ was recorded from
// osd.c.
#define _GNU_SOURCE
#define OWN_OSD
#include "../source/app.h"
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/wait.h>

#include "core/elrs.h"
#include "driver/fans.h"
#include "driver/i2c.h"

app_state_t g_app_state = APP_STATE_VIDEO;
bool g_sdcard_enable, g_sdcard_ready;
int gif_cnt;
bool g_latency_locked;
lv_style_t style_osd;
const lv_font_t conthrax_26 = {.line_height = 1}, robotomono_26 = {.line_height = 2}, lv_font_montserrat_26 = {.line_height = 3};
static uint32_t tick;
static const char *card;

const char *path_app(void) { return "../../mkapp/app"; }
const char *path_extsd(void) { return card; }

// Objects. The first ones are the screens.
enum { MOST = 2200 };
static struct object {
    char kind, hidden;
    short parent, x, y, w, h, align, radius, border, pad, value, font, sources, styled;
    int text_color, background, opacity, border_color, indicator;
    char text[40];
    uint32_t picture;
    const void *data;
} objects[MOST], printed[MOST];
static int count;
static bool starting; // Nothing else runs yet.
static struct object *get(const lv_obj_t *o) {
    if (!starting && pthread_mutex_trylock(&lvgl_mutex) == 0) puts("without the mutex"), abort();
    struct object *object = (struct object *)o;
    if (object < objects || object >= objects + count) puts("bad object"), abort();
    return object;
}
static lv_obj_t *create(char kind, lv_obj_t *parent) {
    objects[count] = (struct object){.kind = kind, .parent = parent ? get(parent) - objects : -1, .x = -1, .y = -1, .w = -1, .h = -1,
        .text_color = -1, .background = -1, .opacity = -1, .border_color = -1, .indicator = -1};
    return (lv_obj_t *)&objects[count++];
}
static uint32_t hash(const void *data, size_t size) {
    uint32_t h = 2166136261;
    for (size_t i = 0; i < size; i++) h = (h ^ ((const uint8_t *)data)[i]) * 16777619;
    return h;
}
static bool wanted(int part, int main) {
    if (part != LV_PART_MAIN && part != LV_PART_INDICATOR) puts("bad part");
    return part == main;
}
static void show(const char *what) {
    // Another thread draws the characters, so leave them out until it is done.
    const bool characters = starting || !strcmp(what, "characters");
    printf("%s\n", what);
    for (int i = 0; i < count; i++) {
        struct object *o = &objects[i];
        if (!characters && o->text[2] == 'x') continue;
        printed[i].data = o->data;
        if (!memcmp(o, &printed[i], sizeof(*o))) continue;
        printf(" %d%c%s in %d at %d,%d size %d,%d", i, o->kind, o->hidden ? " hidden" : "", o->parent, o->x, o->y, o->w, o->h);
        if (o->kind == 'g' || o->kind == 'i') printf(" picture %08x %s times %d", o->picture, o->text, o->sources);
        if (o->kind == 'l') printf(" \"%s\" font %d color %06x", o->text, o->font, o->text_color);
        if (o->kind == 'b') printf(" value %d", o->value);
        if (o->background != -1 || o->opacity != -1) printf(" background %06x %d", o->background, o->opacity);
        if (o->align || o->radius || o->border || o->pad || o->styled) printf(" style %d %d %d %d %d %x %x", o->align, o->radius, o->border, o->pad, o->styled, o->border_color, o->indicator);
        putchar('\n');
        printed[i] = *o;
    }
}

static lv_obj_t *root;
lv_disp_t *lv_disp_get_default(void) { return NULL; }
lv_obj_t *lv_disp_get_scr_act(lv_disp_t *d) { return root; }
lv_obj_t *lv_obj_create(lv_obj_t *p) { return create('o', p); }
lv_obj_t *lv_img_create(lv_obj_t *p) { return create('i', p); }
lv_obj_t *lv_gif_create(lv_obj_t *p) { return create('g', p); }
lv_obj_t *lv_label_create(lv_obj_t *p) { return create('l', p); }
lv_obj_t *lv_bar_create(lv_obj_t *p) { return create('b', p); }
void lv_obj_add_flag(lv_obj_t *o, lv_obj_flag_t f) { if (f == LV_OBJ_FLAG_HIDDEN) get(o)->hidden = 1; else puts("bad flag"); }
void lv_obj_clear_flag(lv_obj_t *o, lv_obj_flag_t f) { get(o); if (f == LV_OBJ_FLAG_HIDDEN) get(o)->hidden = 0; else if (f != LV_OBJ_FLAG_SCROLLABLE) puts("bad flag"); }
void lv_obj_add_style(lv_obj_t *o, lv_style_t *s, lv_style_selector_t p) { get(o)->styled = s == &style_osd; }
void lv_obj_set_pos(lv_obj_t *o, lv_coord_t x, lv_coord_t y) { get(o)->x = x, get(o)->y = y; }
void lv_obj_set_size(lv_obj_t *o, lv_coord_t w, lv_coord_t h) { get(o)->w = w, get(o)->h = h; }
void lv_obj_align(lv_obj_t *o, lv_align_t a, lv_coord_t x, lv_coord_t y) { get(o)->align = a, get(o)->x = x, get(o)->y = y; }
static void source(lv_obj_t *o, const void *src) {
    struct object *object = get(o);
    object->data = src;
    if (*(const uint8_t *)src != 'A') { // Pixels and their size.
        const lv_img_dsc_t *d = src;
        snprintf(object->text, sizeof(object->text), "%dx%d %d", d->header.w, d->header.h, d->header.cf);
        object->picture = hash(d->data, d->data_size);
        return;
    }
    const char *name = strstr(src, "GOGGLE/");
    if (strncmp(src, "A:", 2) || access((const char *)src + 2, F_OK)) printf("no file %s\n", (const char *)src);
    snprintf(object->text, sizeof(object->text), "%s%s", strstr(src, card) ? "card " : "", name ? name + 7 : (const char *)src);
    object->picture = 0;
}
void lv_img_set_src(lv_obj_t *o, const void *src) { source(o, src); }
void lv_gif_set_src(lv_obj_t *o, const void *src) { source(o, src), get(o)->sources++; } // Starts it again.
void lv_label_set_text(lv_obj_t *o, const char *text) { snprintf(get(o)->text, sizeof(get(o)->text), "%s", text); }
void lv_obj_set_style_text_color(lv_obj_t *o, lv_color_t c, lv_style_selector_t p) { get(o)->text_color = c.full; }
void lv_obj_set_style_text_font(lv_obj_t *o, const lv_font_t *f, lv_style_selector_t p) { get(o)->font = f->line_height; }
void lv_obj_set_style_bg_opa(lv_obj_t *o, lv_opa_t v, lv_style_selector_t p) { get(o)->opacity = v; }
void lv_obj_set_style_bg_color(lv_obj_t *o, lv_color_t c, lv_style_selector_t p) {
    if (wanted(p, LV_PART_MAIN)) get(o)->background = c.full; else get(o)->indicator = c.full;
}
void lv_obj_set_style_border_color(lv_obj_t *o, lv_color_t c, lv_style_selector_t p) { get(o)->border_color = c.full; }
void lv_obj_set_style_border_width(lv_obj_t *o, lv_coord_t v, lv_style_selector_t p) { get(o)->border = v; }
void lv_obj_set_style_radius(lv_obj_t *o, lv_coord_t v, lv_style_selector_t p) { get(o)->radius += v + (p ? 1000 : 1); }
void lv_obj_set_style_pad_top(lv_obj_t *o, lv_coord_t v, lv_style_selector_t p) { get(o)->pad += v; }
void lv_obj_set_style_pad_bottom(lv_obj_t *o, lv_coord_t v, lv_style_selector_t p) { get(o)->pad += v * 10; }
void lv_obj_set_style_pad_left(lv_obj_t *o, lv_coord_t v, lv_style_selector_t p) { get(o)->pad += v * 100; }
void lv_obj_set_style_pad_right(lv_obj_t *o, lv_coord_t v, lv_style_selector_t p) { get(o)->pad += v * 1000; }
void lv_bar_set_value(lv_obj_t *o, int32_t v, lv_anim_enable_t a) { get(o)->value = v; }
void lv_refr_now(lv_disp_t *d) { show("now"); }
// Only for the logo at the start, which is not here.
void lv_obj_invalidate(const lv_obj_t *object) { abort(); }
uint32_t lv_timer_handler(void) { return show("draw"), 0; }
uint32_t lv_tick_get(void) { return tick; }
int lvgl_switch_to_720p(void) { return puts("720"), 0; }
int lvgl_switch_to_1080p(void) { return puts("1080"), 0; }

// The rest of the goggles.
int ini_puts(const char *section, const char *key, const char *value, const char *file) { return printf("save %s %s %s\n", section, key, value); }
static battery_warn_level_t level;
static bool low, alert;
battery_warn_level_t battery_warn_level(void) { return level; }
bool battery_is_low(void) { return low; }
bool battery_alert_active(void) { return alert; }
void battery_get_voltage_str(char *text) { sprintf(text, "%dS %d.%dV", 1 + tick % 6, 3 + tick % 2, tick % 10); }
void rtc_get_clock_osd_str(char *date, int date_size, char *clock, int clock_size, char *format, int format_size) {
    snprintf(date, date_size, "2026/10/%02d", tick % 28 + 1);
    snprintf(clock, clock_size, "12:%02d:%02d", tick / 60 % 60, tick % 60);
    snprintf(format, format_size, "%s", tick % 3 ? "PM" : "");
}
static int fpga = 0x54;
static int on_register(int port, int device, int reg) { return printf("read %d:%x %x\n", port, device, reg), fpga; }
static void on_write(int port, int device, int reg, int value) { printf("write %d:%x %x = %x\n", port, device, reg, value), fpga = value; }

static bool large; // What is drawn now, and the last character with it.
static void draw_last_character(void) {
    static uint16_t last = 'a';
    int left = 900, cell = 0; // The first pictures of a screen are its 18 rows of 50 characters.
    while (left -= objects[cell].kind == 'i' && objects[cell].parent == 1 + large) cell++;
    struct object *o = &objects[cell];
    last ^= 'a' ^ 'b';
    pthread_mutex_lock(&lvgl_mutex);
    o->data = NULL;
    pthread_mutex_unlock(&lvgl_mutex);
    fc_osd[17][49] = last;
    osd_signal_update();
    for (int i = 0;; i++) {
        pthread_mutex_lock(&lvgl_mutex);
        bool done = o->data != NULL;
        pthread_mutex_unlock(&lvgl_mutex);
        if (done) break;
        if (i > 5000) puts("never drawn"), fflush(stdout), abort();
        pause_ms(1);
    }
}

// The first time may be the end of a round that began before the last change.
static int wrong;
static void wait_for_drawing(void) {
    draw_last_character(), draw_last_character();
    // Now the same character must have the same picture everywhere.
    static const void *pictures[2][512];
    pthread_mutex_lock(&lvgl_mutex);
    for (int i = 0, cell = 0; cell < 900; i++) {
        if (objects[i].kind != 'i' || objects[i].parent != 1 + large) continue;
        int character = fc_osd[cell / 50][cell % 50];
        if (character == ' ') character = elrs_osd[cell / 50][cell % 50];
        const void **picture = &pictures[large][character];
        if (!*picture) *picture = objects[i].data;
        const bool nothing = character == ' ' && !objects[i].data; // As good as a space.
        if (*picture != objects[i].data && !nothing && wrong++ < 5) fprintf(stderr, "character %d is wrong in cell %d, large %d\n", character, cell, large);
        cell++;
    }
    pthread_mutex_unlock(&lvgl_mutex);
}

static void put(const char *text, int row, int column) {
    for (; *text && column < HD_HMAX; column++) fc_osd[row][column] = (uint8_t)*text++;
}

static void shuffle(void) {
    for (int i = 0; i < OSD_GOGGLE_NUM; i++) g_setting.osd.element[i].show = next(4) != 0;
    g_setting.osd.is_visible = next(4) != 0;
    if (next(8) == 0) g_setting.osd.embedded_mode = next(2);
    g_app_state = next(8) ? APP_STATE_VIDEO : APP_STATE_OSD_ELEMENT_PREV;
    g_source_info.source = next(4);
    g_setting.source.hdzero_band = next(2);
    g_setting.source.analog_channel = next(52);
    g_setting.source.analog_module = next(2);
    g_setting.source.auto_protocol_detect = next(2);
    g_setting.scan.channel = next(16);
    g_setting.elrs.vtx_sent_style = next(2);
    channel_osd_mode = next(3) ? next(31) : 0x80 | next(50);
    channel_osd_preview_proto = next(4);
    channel_osd_preview_band = next(2) ? 0xff : next(3);
    channel_osd_sent = next(3);
    g_setting.power.warning_type = next(4);
    level = next(5), low = next(2), alert = next(3) != 0;
    tick = next(30000);
    g_latency_locked = next(2);
    g_sdcard_enable = next(5) != 0, g_sdcard_ready = next(5) != 0;
    dvr_is_recording = next(2);
    g_setting.fans.top_speed = next(7), fan_speed.top = next(6), fan_speed.left = next(9), fan_speed.right = next(9);
    g_temperature.is_overheat = next(2);
    g_temperature.top = next(900), g_temperature.left = next(900), g_temperature.right = next(900);
    link_quality = next(10);
    vtxTempInfo = next(3) ? 0x80 | next(16) : next(128);
    for (int i = 0; i < 4; i++) rx_status[i / 2].rx_rssi[i % 2] = next(200);
    rx_status[0].rx_valid = next(2), rx_status[1].rx_valid = next(2);
    g_setting.analog_rssi.calib_min = 200 + next(3) * 100, g_setting.analog_rssi.calib_max = 400 + next(3) * 200;
    rtc6715.rssi = next(1200);
    gif_cnt = next(3) ? next(100) : 100;
    if (next(20) == 0) fhd_req = next(2) ? 1 : -1;
#if !defined(HDZGOGGLE)
    osd_element_preview_analog = next(2);
#endif
}

static void names(void) {
    for (int hd = 0; hd < 2; hd++)
        for (int band = 0; band < 3; band++)
            for (int channel = 0; channel < 60; channel++) printf("%s%s", channel2str(hd, band, channel), channel == 59 ? "\n" : " ");
    for (int protocol = 0; protocol < 4; protocol++)
        for (g_setting.source.hdzero_band = 0; g_setting.source.hdzero_band < 2; g_setting.source.hdzero_band++)
            for (int channel = 0; channel < 52; channel++) printf("%s%s", channel2str_tagged(protocol, channel), channel == 51 ? "\n" : " ");
}

static void fonts(void) {
    static const char *const variants[] = {"ARDU", "BTFL", "EMUF", "INAV", "QUIC", "FONE", "ULTR", "", "BTF"};
    for (unsigned i = 0; i < sizeof(variants) / sizeof(*variants); i++) {
        memset(fc_variant, 0, sizeof(fc_variant));
        memcpy(fc_variant, variants[i], strlen(variants[i]));
        for (int size = 0; size < 2; size++) {
            printf("font %s %d\n", variants[i], size);
            load_fc_osd_font(size);
        }
        for (int j = 0; j < 512; j++) fc_osd[j / 50][j % 50] = j;
        wait_for_drawing();
        pthread_mutex_lock(&lvgl_mutex);
        show("characters");
        osd_clear();
        pthread_mutex_unlock(&lvgl_mutex);
        wait_for_drawing();
        pthread_mutex_lock(&lvgl_mutex);
        show("characters");
        pthread_mutex_unlock(&lvgl_mutex);
    }
    memcpy(fc_variant, "BTFL", 5);
}

static void on_log(const char *text) {
    if (strstr(text, "succ")) return;
    const char *name = strstr(text, card);
    if (name) printf("log %.*s(card)%s\n", (int)(name - text), text, name + strlen(card));
    else printf("log %s\n", text);
}

static void run(bool selftest) {
    tracing = false;
    logged = on_log;
    registers = on_register, written = on_write;
    iic_init();
    g_setting = g_setting_defaults;
    g_setting.storage.selftest = selftest;
    root = create('s', NULL);
    starting = true;
    osd_init();
    starting = false;
    pthread_mutex_lock(&lvgl_mutex);
    starting = true, show("start"), starting = false;
    pthread_mutex_unlock(&lvgl_mutex);
    pthread_t thread;
    pthread_create(&thread, NULL, thread_osd, NULL);
    wait_for_drawing();
    if (!selftest) names(), fonts();
    for (int i = 0; i < (selftest ? 200 : 1000); i++) {
        shuffle();
        int row = next(18), column = next(48); // in this order
        put("16.8V", row, column);
        elrs_osd[next(18)][next(50)] = 33 + next(400);
        int request = fhd_req;
        if (request) wait_for_drawing(); // Not in the middle of the old size.
        pthread_mutex_lock(&lvgl_mutex);
        osd_hdzero_update();
        if (request) {
#if !defined(HDZBOXPRO)
            large = request == 1;
#endif
        }
        show("update");
        switch (next(12)) {
        case 0: osd_detecting_show(next(2)), printf("detecting %d\n", osd_is_detecting()); break;
        case 1: osd_show(next(2)); break;
        case 2: osd_update_element_positions(); break;
        case 3:
            for (int j = 0; j < 4; j++) {
                setting_osd_goggle_element_positions_t *p = &g_setting.osd.element[next(OSD_GOGGLE_NUM)].position;
                p->mode_4_3.x = next(1200), p->mode_4_3.y = next(700), p->mode_16_9.x = next(1200), p->mode_16_9.y = next(700);
            }
            osd_update_element_positions();
            break;
        case 4: osd_toggle(), printf("toggle %d %d\n", g_setting.osd.is_visible, channel_osd_mode); break;
        case 5: if (next(5) == 0) osd_clear(); break;
        }
        show("then");
        pthread_mutex_unlock(&lvgl_mutex);
        if (next(3) == 0 || request) {
            wait_for_drawing();
            pthread_mutex_lock(&lvgl_mutex);
            show("characters");
            pthread_mutex_unlock(&lvgl_mutex);
        }
    }
    fflush(stdout);
}

static void shell(const char *format, const char *a, const char *b) {
    char command[300];
    int status;
    snprintf(command, sizeof(command), format, a, b);
    pid_t pid = fork();
    if (!pid) execl("/bin/sh", "sh", "-c", command, NULL), _exit(127);
    if (waitpid(pid, &status, 0) != pid || status) puts(command), abort();
}

int main(void) {
    char place[] = "/tmp/hdz-osd-XXXXXX";
    static char card_path[64];
    if (!mkdtemp(place)) abort();
    snprintf(card_path, sizeof(card_path), "%s", place);
    card = card_path;
    // A card with its own pictures: two of the goggles, and a font with lines
    // between the characters.
    shell("mkdir -p %s/resource/OSD/FC %s/resource/OSD/GOGGLE/FHD", card, card);
    shell("cp ../../mkapp/app/resource/OSD/GOGGLE/ant1.bmp %s/resource/OSD/GOGGLE/ant2.bmp", card, NULL);
    shell("cp ../../mkapp/app/resource/OSD/GOGGLE/lowBattery.gif %s/resource/OSD/GOGGLE/FHD", card, NULL);
    shell("cp ../../mkapp/app/resource/OSD/FC/ULTR_000.bmp %s/resource/OSD/FC/EMUF_000.bmp", card, NULL);
    setvbuf(stdout, NULL, _IOFBF, 1 << 20);
    if (fork() == 0) run(true), _exit(wrong != 0);
    int status;
    wait(&status);
    run(false);
    fflush(stdout);
    _exit(wrong || status);
}
