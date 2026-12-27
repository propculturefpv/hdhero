#include "page_spectrum.h"

#include <stdio.h>
#include <string.h>

#include <log/log.h>
#include <minIni.h>

#include "../conf/ui.h"

#include "core/settings.h"
#include "core/scan_core.h"
#include "core/spectrum.h"
#include "driver/rtc6715.h"
#include "lang/language.h"
#include "ui/page_common.h"
#include "ui/ui_style.h"
#include "util/time.h"

#if defined(HDZBOXPRO) || defined(HDZGOGGLE2)

enum {
    ROW_CHART = 0,
    ROW_READOUT,
    ROW_RANGE,
    ROW_STEP,
    ROW_PEAK_HOLD,
    ROW_RESET_PEAKS,
    ROW_BACK,
    ROW_COUNT
};

enum {
    RANGE_5G8 = 0, // the bands an analog pilot actually flies
    RANGE_WIDE,    // everything the synthesiser reaches, including band L
    RANGE_ZOOM,    // around the currently selected channel
    RANGE_COUNT
};

// Selectable sweep steps. All are multiples of the synthesiser's 2MHz grid.
static const uint16_t step_mhz[] = {2, 4, 8};

// Redraw interval. The sweep runs on its own thread, so this only decides how
// often the trace is copied into the chart.
#define REFRESH_MS 150

// Never squash the trace into less than this many millivolts of range when
// autoscaling, or receiver noise fills the whole chart.
#define MIN_SPAN_MV 200

#define CHART_MAX 1000

static lv_coord_t col_dsc[] = {UI_SPECTRUM_COLS};
static lv_coord_t row_dsc[] = {UI_SPECTRUM_ROWS};

static btn_group_t btn_group_range;
static btn_group_t btn_group_step;
static btn_group_t btn_group_peak;

static lv_obj_t *chart;
static lv_chart_series_t *series_live;
static lv_chart_series_t *series_peak;
static lv_obj_t *readout_label;

static lv_coord_t live_points[SPECTRUM_MAX_BINS];
static lv_coord_t peak_points[SPECTRUM_MAX_BINS];

static bool page_active = false;
static uint32_t last_refresh_ms = 0;
static int range_sel = RANGE_5G8;
static int step_sel = 0;
static bool peak_hold = true;

static void current_range(uint16_t *start, uint16_t *stop) {
    switch (range_sel) {
    case RANGE_WIDE:
        *start = RTC6715_FREQ_MIN_MHZ;
        *stop = RTC6715_FREQ_MAX_MHZ;
        break;

    case RANGE_ZOOM: {
        uint16_t centre = spectrum_channel_freq(g_setting.source.analog_channel - 1);
        if (centre == 0) {
            centre = 5800;
        }
        *start = (centre > RTC6715_FREQ_MIN_MHZ + 40) ? (uint16_t)(centre - 40) : RTC6715_FREQ_MIN_MHZ;
        *stop = (centre + 40 < RTC6715_FREQ_MAX_MHZ) ? (uint16_t)(centre + 40) : RTC6715_FREQ_MAX_MHZ;
        break;
    }

    case RANGE_5G8:
    default:
        *start = 5645;
        *stop = 5945;
        break;
    }
}

static void restart_sweep(void) {
    uint16_t start, stop;
    current_range(&start, &stop);
    spectrum_start(start, stop, step_mhz[step_sel]);

    spectrum_t snap;
    spectrum_get(&snap);

    memset(live_points, 0, sizeof(live_points));
    memset(peak_points, 0, sizeof(peak_points));

    lv_chart_set_point_count(chart, snap.bin_count ? snap.bin_count : 1);
    lv_chart_refresh(chart);
}

static void update_readout(const spectrum_t *snap) {
    char buf[256];
    char name[4] = "";

    int peak_bin = -1;
    uint16_t peak_mv = 0;
    for (uint16_t i = 0; i < snap->bin_count; i++) {
        uint16_t mv = peak_hold ? snap->bins[i].peak_mv : snap->bins[i].rssi_mv;
        if (mv > peak_mv) {
            peak_mv = mv;
            peak_bin = (int)i;
        }
    }

    if (peak_bin < 0) {
        snprintf(buf, sizeof(buf), "%s...", _lang("Sweeping"));
        lv_label_set_text(readout_label, buf);
        return;
    }

    uint16_t freq = snap->bins[peak_bin].freq_mhz;
    int channel = spectrum_nearest_channel(freq);
    if (channel >= 0) {
        spectrum_channel_name(channel, name, sizeof(name));
    }

    snprintf(buf, sizeof(buf),
             "#FFB000 %s: %d MHz%s%s#   %d.%02d V   |   %d-%d MHz, %d MHz %s, %d %s   |   %u ms/%s%s",
             _lang("Peak"), freq,
             name[0] ? " " : "", name,
             peak_mv / 1000, (peak_mv % 1000) / 10,
             snap->start_mhz, snap->stop_mhz, snap->step_mhz, _lang("step"),
             snap->bin_count, _lang("bins"),
             snap->sweep_ms, _lang("sweep"),
             snap->fast_adc ? "" : " (slow ADC)");

    lv_label_set_text(readout_label, buf);
}

static lv_coord_t scale_mv(uint16_t mv, uint16_t lo, uint16_t hi) {
    if (mv == 0 || hi <= lo) {
        return 0;
    }
    if (mv <= lo) {
        return 0;
    }
    if (mv >= hi) {
        return CHART_MAX;
    }
    return (lv_coord_t)(((uint32_t)(mv - lo) * CHART_MAX) / (hi - lo));
}

static void refresh_chart(void) {
    static spectrum_t snap;
    spectrum_get(&snap);

    if (snap.bin_count == 0) {
        return;
    }

    // The scale always covers what was measured, so a receiver that was never
    // calibrated still draws a trace. The calibration, if any, widens it so
    // that sweeps can be compared.
    uint16_t lo = 0xffff, hi = 0;
    for (uint16_t i = 0; i < snap.bin_count; i++) {
        const uint16_t live = snap.bins[i].rssi_mv;
        const uint16_t peak = snap.bins[i].peak_mv;
        if (live != 0 && live < lo)
            lo = live;
        if (peak > hi)
            hi = peak;
    }
    if (hi == 0)
        lo = 0;
    if (g_setting.analog_rssi.calib_max > g_setting.analog_rssi.calib_min + 50) {
        if (g_setting.analog_rssi.calib_min < lo)
            lo = g_setting.analog_rssi.calib_min;
        if (g_setting.analog_rssi.calib_max > hi)
            hi = g_setting.analog_rssi.calib_max;
    }
    if (hi < lo + MIN_SPAN_MV)
        hi = (uint16_t)(lo + MIN_SPAN_MV);

    for (uint16_t i = 0; i < snap.bin_count; i++) {
        live_points[i] = scale_mv(snap.bins[i].rssi_mv, lo, hi);
        peak_points[i] = peak_hold ? scale_mv(snap.bins[i].peak_mv, lo, hi) : 0;
    }

    lv_chart_refresh(chart);
    update_readout(&snap);
}

static lv_obj_t *page_spectrum_create(lv_obj_t *parent, panel_arr_t *arr) {
    char buf[128];

    lv_obj_t *page = lv_menu_page_create(parent, NULL);
    lv_obj_clear_flag(page, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_size(page, UI_PAGE_VIEW_SIZE);
    lv_obj_add_style(page, &style_subpage, LV_PART_MAIN);

    lv_obj_t *section = lv_menu_section_create(page);
    lv_obj_add_style(section, &style_submenu, LV_PART_MAIN);
    lv_obj_set_size(section, UI_PAGE_VIEW_SIZE);

    snprintf(buf, sizeof(buf), "%s:", _lang(pp_spectrum.name));
    create_text(NULL, section, false, buf, LV_MENU_ITEM_BUILDER_VARIANT_2);

    lv_obj_t *cont = lv_obj_create(section);
    lv_obj_set_size(cont, UI_PAGE_VIEW_SIZE);
    lv_obj_set_pos(cont, 0, 0);
    lv_obj_set_layout(cont, LV_LAYOUT_GRID);
    lv_obj_clear_flag(cont, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_add_style(cont, &style_context, LV_PART_MAIN);

    lv_obj_set_style_grid_column_dsc_array(cont, col_dsc, 0);
    lv_obj_set_style_grid_row_dsc_array(cont, row_dsc, 0);

    create_select_item(arr, cont);

    // The chart and the readout are not stops for the selection highlight.
    lv_obj_clear_flag(arr->panel[ROW_CHART], FLAG_SELECTABLE);
    lv_obj_clear_flag(arr->panel[ROW_READOUT], FLAG_SELECTABLE);

    chart = lv_chart_create(cont);
    lv_chart_set_type(chart, LV_CHART_TYPE_LINE);
    lv_chart_set_range(chart, LV_CHART_AXIS_PRIMARY_Y, 0, CHART_MAX);
    lv_chart_set_div_line_count(chart, 5, 9);
    lv_obj_set_style_size(chart, 0, LV_PART_INDICATOR); // no per-point dots
    lv_obj_set_style_bg_color(chart, lv_color_hex(0x101010), LV_PART_MAIN);
    lv_obj_set_style_border_color(chart, lv_color_hex(0x505050), LV_PART_MAIN);
    lv_obj_set_style_line_color(chart, lv_color_hex(0x404040), LV_PART_MAIN); // grid
    lv_obj_set_grid_cell(chart, LV_GRID_ALIGN_STRETCH, 1, 5,
                         LV_GRID_ALIGN_STRETCH, ROW_CHART, 1);

    series_peak = lv_chart_add_series(chart, lv_color_hex(0x909090), LV_CHART_AXIS_PRIMARY_Y);
    series_live = lv_chart_add_series(chart, lv_color_hex(THEME_ACCENT), LV_CHART_AXIS_PRIMARY_Y);
    lv_chart_set_ext_y_array(chart, series_peak, peak_points);
    lv_chart_set_ext_y_array(chart, series_live, live_points);

    readout_label = lv_label_create(cont);
    lv_label_set_recolor(readout_label, true);
    lv_label_set_text(readout_label, "");
    lv_obj_set_style_text_font(readout_label, UI_PAGE_LABEL_FONT, 0);
    lv_obj_set_style_text_align(readout_label, LV_TEXT_ALIGN_LEFT, 0);
    lv_obj_set_style_text_color(readout_label, lv_color_hex(TEXT_COLOR_DEFAULT), 0);
    lv_obj_set_grid_cell(readout_label, LV_GRID_ALIGN_START, 1, 5,
                         LV_GRID_ALIGN_CENTER, ROW_READOUT, 1);

    create_btn_group_item(&btn_group_range, cont, 3, _lang("Range"),
                          _lang("5.8G"), _lang("Wide"), _lang("Zoom"), "", ROW_RANGE);
    create_btn_group_item(&btn_group_step, cont, 3, _lang("Step"),
                          "2M", "4M", "8M", "", ROW_STEP);
    create_btn_group_item(&btn_group_peak, cont, 2, _lang("Peak Hold"),
                          _lang("On"), _lang("Off"), "", "", ROW_PEAK_HOLD);

    snprintf(buf, sizeof(buf), "%s", _lang("Reset Peaks"));
    create_label_item(cont, buf, 1, ROW_RESET_PEAKS, 3);

    snprintf(buf, sizeof(buf), "< %s", _lang("Back"));
    create_label_item(cont, buf, 1, ROW_BACK, 1);

    range_sel = (int)ini_getl("spectrum", "range", RANGE_5G8, SETTING_INI);
    if (range_sel < 0 || range_sel >= RANGE_COUNT) {
        range_sel = RANGE_5G8;
    }
    step_sel = (int)ini_getl("spectrum", "step", 0, SETTING_INI);
    if (step_sel < 0 || step_sel >= (int)(sizeof(step_mhz) / sizeof(step_mhz[0]))) {
        step_sel = 0;
    }
    peak_hold = ini_getl("spectrum", "peak_hold", 1, SETTING_INI) != 0;

    btn_group_set_sel(&btn_group_range, range_sel);
    btn_group_set_sel(&btn_group_step, step_sel);
    btn_group_set_sel(&btn_group_peak, peak_hold ? 0 : 1);

    return page;
}

static void on_enter(void) {
    // Take the receiver: on Goggle 2 this is the same tuner feeding the analog
    // picture, so anything showing behind the menu will break up while sweeping.
    rtc6715.init(1, 0);
    page_active = true;
    last_refresh_ms = time_ms();
    restart_sweep();
}

static void on_exit(void) {
    page_active = false;
    spectrum_stop();
    rtc6715.init(0, 0);
    scan_core_notify_analog_powered_off();
}

static void on_update(uint32_t delta_ms) {
    (void)delta_ms;

    if (!page_active) {
        return;
    }

    uint32_t now = time_ms();
    if (now - last_refresh_ms < REFRESH_MS) {
        return;
    }
    last_refresh_ms = now;

    refresh_chart();
}

static void on_click(uint8_t key, int sel) {
    (void)key;

    switch (sel) {
    case ROW_RANGE:
        btn_group_toggle_sel(&btn_group_range);
        range_sel = btn_group_get_sel(&btn_group_range);
        ini_putl("spectrum", "range", range_sel, SETTING_INI);
        restart_sweep();
        break;

    case ROW_STEP:
        btn_group_toggle_sel(&btn_group_step);
        step_sel = btn_group_get_sel(&btn_group_step);
        ini_putl("spectrum", "step", step_sel, SETTING_INI);
        restart_sweep();
        break;

    case ROW_PEAK_HOLD:
        btn_group_toggle_sel(&btn_group_peak);
        peak_hold = btn_group_get_sel(&btn_group_peak) == 0;
        ini_putl("spectrum", "peak_hold", peak_hold ? 1 : 0, SETTING_INI);
        if (!peak_hold) {
            spectrum_reset_peaks();
        }
        break;

    case ROW_RESET_PEAKS:
        spectrum_reset_peaks();
        break;

    default:
        break;
    }
}

page_pack_t pp_spectrum = {
    .p_arr = {
        .cur = ROW_RANGE,
        .max = ROW_COUNT,
    },
    .name = "Spectrum",
    .create = page_spectrum_create,
    .enter = on_enter,
    .exit = on_exit,
    .on_created = NULL,
    .on_update = on_update,
    .on_roller = NULL,
    .on_click = on_click,
    .on_right_button = NULL,
};

#endif
