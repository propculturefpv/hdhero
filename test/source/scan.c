// Channels, probes and what happens while there is no picture, with made up
// transmitters. expected/scan-* was recorded from scan_core.c.
#include "app.h"

// What is in the air: one HDZero and one analog transmitter.
static struct {
    int band, channel, bandwidth, gain; // band -1: none
    int analog, mv;                     // analog -1: none
} air;
static int band, channel; // Where the HDZero receivers are.
static int analog;        // Where the analog one is.

static int row_of(int hdzero_band, int hdzero_channel) {
    for (size_t i = 0; i < scan_freq_table_len; i++)
        if (scan_freq_table[i].hdz_band == hdzero_band && scan_freq_table[i].hdz_channel == hdzero_channel) return i;
    return -1;
}

app_state_t g_app_state;
void app_state_push(app_state_t state) { call("state %d", g_app_state = state); }
void app_switch_to_analog(bool av_in) { call("to analog %d channel %d", av_in, g_setting.source.analog_channel); }
void app_switch_to_hdzero(bool is_default) { call("to HDZero band %d channel %d", g_setting.source.hdzero_band, g_setting.scan.channel); }
void HDZero_open(int bw) { call("open %d", g_hw_stat.hdz_bw = bw); }
void HDZero_Close() { call("close"); }
void DM6302_SetChannel(uint8_t b, uint8_t c) { call("tune %d %d", band = b, channel = c); }
void DM6302_get_gain(uint8_t *gain) {
    bool here = air.band == band && air.channel == channel;
    for (int i = 0; i < 4; i++) gain[i] = here ? air.gain - i * 3 % 4 : i * 2;
}
void DM5680_clear_vldflg() {
    call("clear");
    rx_status[0].rx_valid = rx_status[1].rx_valid = 0;
}
void DM5680_req_vldflg() {
    call("ask");
    bool here = air.band == band && air.channel == channel && air.bandwidth == g_hw_stat.hdz_bw;
    rx_status[air.gain & 1].rx_valid = here;
}
static void analog_init(bool power, bool audio) { call("analog %d %d", power, audio); }
static void analog_tune(int to) { call("analog tune %d", analog = to); }
rtc6715_t rtc6715 = {.init = analog_init, .set_ch = analog_tune};
int rtc6715_get_rssi(void) {
    int row = row_of(air.band, air.channel);
    if (air.analog == analog || (row >= 0 && scan_freq_table[row].analog_channel == analog)) return air.mv;
    return air.gain - 40; // now and then it cannot be read
}

static void change_air(void) {
    air.band = (int)next(3) - 1;
    air.channel = next(air.band == 1 ? 8 : 12);
    air.bandwidth = next(2);
    air.gain = 10 + next(60);
    air.analog = (int)next(60) - 12;
    air.mv = 200 + next(2500);
}

static void change_settings(void) {
    g_setting.source.hdzero_bw = next(3);
    g_setting.source.auto_protocol_detect = next(3);
    g_setting.analog_rssi.calib_min = next(4) * 200;
    g_setting.analog_rssi.calib_max = next(5) * 600;
}

static void result(scan_result_t r) {
    call("= protocol %d strength %d gain %d mv %d bw %d detected %d", r.protocol, r.strength, r.hdz_gain, r.analog_mv,
         r.hdz_bw, g_hdz_detected_bw);
}

static void tables(void) {
    for (size_t i = 0; i < scan_freq_table_len; i++) {
        const scan_freq_entry_t *e = &scan_freq_table[i];
        printf("%d: %d %d %d\n", e->freq_mhz, e->hdz_band, e->hdz_channel, e->analog_channel);
    }
    for (int i = 0; i < 48; i++) printf("%d ", scan_analog_idx_to_mhz[i]);
    putchar('\n');
    for (int mhz = 5300; mhz < 5960; mhz++) printf("%d ", scan_freq_table_find_by_mhz(mhz));
    putchar('\n');
    for (int i = -2; i < 51; i++) {
        const scan_freq_entry_t *e = scan_band_order_entry(i);
        printf("%d ", e ? (int)(e - scan_freq_table) : -1);
    }
    putchar('\n');
    for (int b = -1; b < 3; b++)
        for (int c = -1; c < 13; c++) printf("%d", scan_hdz_is_dual(b, c));
    for (int c = -1; c < 50; c++) printf("%d", scan_analog_is_dual(c));
    putchar('\n');
}

static void probes(void) {
    for (int i = 0; i < 600; i++) {
        change_air();
        change_settings();
        HDZero_open(next(2));
        // Mostly look where something is.
        int row = next(4) ? row_of(air.band, air.channel) : -1;
        if (row < 0) row = next(scan_freq_table_len);
        const scan_freq_entry_t *entry = &scan_freq_table[row];
        printf("- %d MHz\n", entry->freq_mhz);
        uint8_t gain = 0, bw = 9, list[2] = {9, 9};
        bool valid = false;
        // The probe comes first and on its own: C does not say in which order
        // the arguments of a call are worked out.
        if (entry->hdz_band >= 0) {
            int found = scan_probe_hdzero(entry->hdz_band, entry->hdz_channel, &gain, &valid);
            call("= %d %d %d", found, gain, valid);
            scan_probe_hdzero(entry->hdz_band, entry->hdz_channel, NULL, NULL);
            found = scan_probe_hdzero_sweep(entry->hdz_band, entry->hdz_channel, &gain, &bw);
            call("= %d %d %d", found, gain, bw);
            scan_probe_hdzero_sweep(entry->hdz_band, entry->hdz_channel, NULL, NULL);
        }
        int count = scan_hdz_bw_list(list);
        call("= %d: %d %d", count, list[0], list[1]);
#if !defined(HDZGOGGLE)
        if (entry->analog_channel >= 0) {
            uint16_t mv = 0;
            int found = scan_probe_analog(entry->analog_channel, &mv, &valid);
            call("= %d %d %d", found, mv, valid);
            scan_probe_analog(entry->analog_channel, NULL, NULL);
        }
        result(scan_probe_both(entry));
        result(scan_probe_both_sweep(entry, &bw));
        call("= %d", bw);
        result(scan_probe_both_sweep(entry, NULL));
#endif
    }
}

static void ticks(void) {
    for (int i = 0; i < 100000; i++) {
        if (i % 250 == 0) {
            change_settings();
            g_source_info.source = next(5) ? next(2) * SOURCE_AV_MODULE : (source_t)next(5);
            g_app_state = next(6) ? APP_STATE_VIDEO : APP_STATE_MAINMENU;
            g_setting.source.hdzero_band = next(2);
            g_setting.scan.channel = 1 + next(g_setting.source.hdzero_band ? 8 : 12);
            g_setting.source.analog_channel = 1 + next(48);
            channel_osd_mode = next(8) ? next(31) : 0x80 | next(12);
            defer = next(4) == 0;
            band = g_setting.source.hdzero_band, channel = g_setting.scan.channel - 1;
            printf("- source %d state %d band %d channel %d analog %d osd %x auto %d bw %d\n", g_source_info.source,
                   g_app_state, band, channel, g_setting.source.analog_channel, channel_osd_mode,
                   g_setting.source.auto_protocol_detect, g_setting.source.hdzero_bw);
        }
        if (i % 125 == 0) {
            change_air();
            if (next(5)) { // Something can be found here.
                int row = g_source_info.source == SOURCE_HDZERO ? row_of(band, channel) : -1;
                for (size_t j = 0; row < 0 && j < scan_freq_table_len; j++)
                    if (scan_freq_table[j].analog_channel == g_setting.source.analog_channel - 1) row = j;
                if (next(4)) air.analog = row < 0 ? -1 : scan_freq_table[row].analog_channel;
                if (next(2) && row >= 0) air.band = scan_freq_table[row].hdz_band, air.channel = scan_freq_table[row].hdz_channel;
            }
            rx_status[next(2)].rx_valid = next(4) == 0;
            g_source_info.av_bay_status = next(4) == 0;
        }
        if (next(40) == 0) skip_time(next(4));
        scan_core_hdz_bw_tick();
#if !defined(HDZGOGGLE)
        if (next(900) == 0) scan_core_notify_analog_powered_off();
        if (next(900) == 0) scan_core_notify_analog_powered_on();
        scan_core_idle_tick();
#endif
        if (i % 125 == 0) call("= source %d detected %d", g_source_info.source, g_hdz_detected_bw);
    }
}

int main(void) {
    tracing = false;
    freeze_time();
    setvbuf(stdout, NULL, _IOFBF, 1 << 20);
    g_setting = g_setting_defaults;
    tables();
    probes();
    ticks();
    fflush(stdout);
    _exit(0);
}
