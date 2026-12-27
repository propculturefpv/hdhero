// Loads made-up settings files and prints every setting, and what is in the file
// afterwards. expected/ holds what the C version of settings.c made of them.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "core/dvr.h"
#include <log/log.h>

#include "core/settings.h"
#include "ui/page_common.h"

#define NUMBER(field) printf(" %ld", (long)g_setting.field)
#define TEXT(field)   printf(" '%s'", g_setting.field)

int log_printf(const char *file, const char *func, int line, const int level, const char *format, ...) { return 0; }
void log_line(const char *file, const char *func, int line, int level, const char *text) {}
bool log_file_open(const char *path) { return false; }
void dvr_trace_set_enabled(bool enabled) {}

static const char *keys[][2] = {
    {"fans", "auto"},
    {"fans", "top_speed"},
    {"fans", "left_speed"},
    {"fans", "right_speed"},
    {"source", "analog_module"},
    {"source", "analog_format"},
    {"source", "analog_auto"},
    {"source", "analog_ratio"},
    {"source", "hdzero_band"},
    {"scan", "channel"},
    {"source", "hdzero_bw"},
    {"source", "analog_channel"},
    {"source", "auto_protocol_detect"},
    {"source", "analog_scan_band"},
    {"source", "scan_mode_initial"},
    {"autoscan", "status"},
    {"autoscan", "source"},
    {"autoscan", "last_source"},
    {"autoscan", "load_from_boot"},
    {"osd", "orbit"},
    {"osd", "embedded_mode"},
    {"osd", "startup_visibility"},
    {"osd", "is_visible"},
    {"power", "voltage_mv"},
    {"power", "voltage_gradual_mv"},
    {"power", "warning_type"},
    {"power", "cell_count_mode"},
    {"power", "cell_count"},
    {"power", "osd_display_mode"},
    {"power", "power_ana_rx"},
    {"power", "external_analog_power_auto"},
    {"power", "calibration_offset_mv"},
    {"record", "mode_manual"},
    {"record", "format_ts"},
    {"record", "bitrate_scale"},
    {"record", "rc_mode"},
    {"record", "vbr_quality"},
    {"record", "vbr_max_qp"},
    {"record", "osd"},
    {"record", "osd_subtitles"},
    {"record", "audio"},
    {"record", "audio_source"},
    {"record", "audio_volume"},
    {"record", "dvr_audio_volume_v2"},
    {"record", "dvr_audio_volume"},
    {"record", "live_audio_volume"},
    {"record", "mic_gain"},
    {"record", "linein_gain"},
    {"record", "naming"},
    {"record", "stop_delay_seconds"},
    {"record", "rolling"},
    {"image", "oled"},
    {"image", "auto_off"},
    {"image", "brightness"},
    {"image", "saturation"},
    {"image", "contrast"},
    {"image", "analog_brightness"},
    {"image", "analog_saturation"},
    {"image", "analog_contrast"},
    {"image", "hdzero_brightness"},
    {"image", "hdzero_saturation"},
    {"image", "hdzero_contrast"},
    {"ht", "enable"},
    {"ht", "max_angle"},
    {"ht", "acc_x"},
    {"ht", "acc_y"},
    {"ht", "acc_z"},
    {"ht", "gyr_x"},
    {"ht", "gyr_y"},
    {"ht", "gyr_z"},
    {"ht", "gyr_cal_range_idx"},
    {"ht", "alarm_state"},
    {"ht", "alarm_angle"},
    {"elrs", "enable"},
    {"elrs", "vtx_send_enable"},
    {"elrs", "auto_send_vtx"},
    {"elrs", "vtx_sent_osd"},
    {"elrs", "vtx_sent_style"},
    {"clock", "year"},
    {"clock", "month"},
    {"clock", "day"},
    {"clock", "hour"},
    {"clock", "min"},
    {"clock", "sec"},
    {"clock", "format"},
    {"inputs", "roller"},
    {"inputs", "left_click"},
    {"inputs", "left_press"},
    {"inputs", "right_click"},
    {"inputs", "right_press"},
    {"inputs", "right_double_click"},
    {"wifi", "enable"},
    {"wifi", "mode"},
    {"wifi", "clientid"},
    {"wifi", "ap_ssid"},
    {"wifi", "ap_passwd"},
    {"wifi", "sta_ssid"},
    {"wifi", "sta_passwd"},
    {"wifi", "dhcp"},
    {"wifi", "ip_addr"},
    {"wifi", "netmask"},
    {"wifi", "gateway"},
    {"wifi", "dns"},
    {"wifi", "rf_channel"},
    {"wifi", "root_pw"},
    {"wifi", "ssh"},
    {"storage", "logging"},
    {"analog_rssi", "calib_min"},
    {"analog_rssi", "calib_max"},
    {"language", "lang"},
};
#define KEYS (int)(sizeof(keys) / sizeof(keys[0]))
static const char *elements[] = {
    "topfan_speed",
    "latency_lock",
    "vtx_temp",
    "vrx_temp",
    "battery_low",
    "battery_voltage",
    "clock_date",
    "clock_time",
    "channel",
    "sd_rec",
    "vlq",
    "ant0",
    "ant1",
    "ant2",
    "ant3",
    "goggle_temp_top",
    "goggle_temp_left",
    "goggle_temp_right",
    "analog_rssi_bar",
};

static unsigned next(unsigned below) {
    static unsigned state = 1;
    state = state * 1103515245 + 12345;
    return (state >> 16) % below;
}

static void put_value(FILE *file) {
    static const char *words[] = {"true", "false", "", "12 words", "\"in quotes\"", "0x10", "yes"};
    switch (next(8)) {
    case 0: fprintf(file, "%s\n", words[next(7)]); break;
    case 1: fprintf(file, "%u\n", next(256)); break;
    case 2: fprintf(file, "%u\n", 2700 + next(1600)); break;
    case 3: fprintf(file, "%d\n", -(int)next(40)); break;
    case 4: fprintf(file, "%s\n", words[next(2)]); break;
    default: fprintf(file, "%u\n", next(13));
    }
}

static bool first_of_section(int key) {
    for (int i = 0; i < key; i++)
        if (!strcmp(keys[i][0], keys[key][0])) return false;
    return true;
}

static void put_section(FILE *file, const char *section, bool values) {
    fprintf(file, "[%s]\n", section);
    for (int i = 0; i < KEYS; i++) {
        if (strcmp(keys[i][0], section)) continue;
        if (!strcmp(keys[i][1], "ap_passwd") || !strcmp(keys[i][1], "root_pw"))
            fprintf(file, "%s=abcdefgh\n", keys[i][1]); // Else they become random.
        else if (values && next(3)) {
            fprintf(file, "%s=", keys[i][1]);
            put_value(file);
        }
    }
    for (size_t i = 0; values && !strcmp(section, "osd") && i < sizeof(elements) / sizeof(elements[0]); i++) {
        static const char *parts[] = {"show", "pos_4_3_x", "pos_4_3_y", "pos_16_9_x", "pos_16_9_y"};
        for (int part = 0; part < 5; part++) {
            if (next(2)) continue;
            fprintf(file, "element_%s_%s=", elements[i], parts[part]);
            put_value(file);
        }
    }
}

static void show(void) {
    NUMBER(scan.channel);
    NUMBER(scan.analog_channel);
    NUMBER(fans.top_speed);
    NUMBER(fans.auto_mode);
    NUMBER(fans.left_speed);
    NUMBER(fans.right_speed);
    NUMBER(autoscan.status);
    NUMBER(autoscan.last_source);
    NUMBER(autoscan.source);
    NUMBER(autoscan.load_from_boot);
    NUMBER(power.voltage);
    NUMBER(power.warning_voltage_gradual);
    NUMBER(power.display_voltage);
    NUMBER(power.warning_type);
    NUMBER(power.cell_count_mode);
    NUMBER(power.cell_count);
    NUMBER(power.osd_display_mode);
    NUMBER(power.power_ana);
    NUMBER(power.calibration_offset);
    NUMBER(source.analog_module);
    NUMBER(source.analog_format);
    NUMBER(source.analog_auto);
    NUMBER(source.analog_ratio);
    NUMBER(source.hdzero_band);
    NUMBER(source.hdzero_bw);
    NUMBER(source.analog_channel);
    NUMBER(source.auto_protocol_detect);
    NUMBER(source.analog_scan_band);
    NUMBER(source.scan_mode_initial);
    NUMBER(record.mode_manual);
    NUMBER(record.format_ts);
    NUMBER(record.bitrate_scale);
    NUMBER(record.osd);
    NUMBER(record.osd_subtitles);
    NUMBER(record.audio);
    NUMBER(record.audio_source);
    NUMBER(record.dvr_audio_volume);
    NUMBER(record.live_audio_volume);
    NUMBER(record.mic_gain);
    NUMBER(record.linein_gain);
    NUMBER(record.naming);
    NUMBER(record.rc_mode);
    NUMBER(record.vbr_quality);
    NUMBER(record.vbr_max_qp);
    NUMBER(record.stop_delay_seconds);
    NUMBER(record.rolling);
    NUMBER(image.oled);
    NUMBER(image.auto_off);
    NUMBER(image.analog.brightness);
    NUMBER(image.analog.saturation);
    NUMBER(image.analog.contrast);
    NUMBER(image.hdzero.brightness);
    NUMBER(image.hdzero.saturation);
    NUMBER(image.hdzero.contrast);
    NUMBER(ht.enable);
    NUMBER(ht.max_angle);
    NUMBER(ht.acc_x);
    NUMBER(ht.acc_y);
    NUMBER(ht.acc_z);
    NUMBER(ht.gyr_x);
    NUMBER(ht.gyr_y);
    NUMBER(ht.gyr_z);
    NUMBER(ht.alarm_state);
    NUMBER(ht.alarm_angle);
    NUMBER(ht.alarm_delay);
    NUMBER(ht.alarm_pattern);
    NUMBER(ht.alarm_on_arm);
    NUMBER(ht.alarm_on_video);
    NUMBER(elrs.enable);
    NUMBER(elrs.vtx_send_enable);
    NUMBER(elrs.auto_send_vtx);
    NUMBER(elrs.vtx_sent_osd);
    NUMBER(elrs.vtx_sent_style);
    NUMBER(wifi.enable);
    NUMBER(wifi.mode);
    TEXT(wifi.clientid);
    TEXT(wifi.ssid[0]);
    TEXT(wifi.ssid[1]);
    TEXT(wifi.passwd[0]);
    TEXT(wifi.passwd[1]);
    NUMBER(wifi.dhcp);
    TEXT(wifi.ip_addr);
    TEXT(wifi.netmask);
    TEXT(wifi.gateway);
    TEXT(wifi.dns);
    NUMBER(wifi.rf_channel);
    TEXT(wifi.root_pw);
    NUMBER(wifi.ssh);
    NUMBER(osd.orbit);
    NUMBER(osd.embedded_mode);
    NUMBER(osd.startup_visibility);
    NUMBER(osd.is_visible);
    for (int i = 0; i < OSD_GOGGLE_NUM; i++) {
        NUMBER(osd.element[i].show);
        NUMBER(osd.element[i].position.mode_4_3.x);
        NUMBER(osd.element[i].position.mode_4_3.y);
        NUMBER(osd.element[i].position.mode_16_9.x);
        NUMBER(osd.element[i].position.mode_16_9.y);
    }
    NUMBER(clock.year);
    NUMBER(clock.month);
    NUMBER(clock.day);
    NUMBER(clock.hour);
    NUMBER(clock.min);
    NUMBER(clock.sec);
    NUMBER(clock.format);
    NUMBER(inputs.roller);
    NUMBER(inputs.left_click);
    NUMBER(inputs.left_press);
    NUMBER(inputs.right_click);
    NUMBER(inputs.right_press);
    NUMBER(inputs.right_double_click);
    NUMBER(ease.no_dial);
    NUMBER(storage.logging);
    NUMBER(storage.selftest);
    NUMBER(language.lang);
    NUMBER(analog_rssi.calib_min);
    NUMBER(analog_rssi.calib_max);
    NUMBER(has_all_features);
    putchar('\n');
}

int main(void) {
    char folder[] = "/tmp/settings-XXXXXX";
    if (!mkdtemp(folder) || chdir(folder)) return 1;
    for (int round = 0; round < 80; round++) {
        FILE *file = fopen(SETTING_INI, "w");
        fprintf(file, "[settings]\nfile_version=1\n");
        for (int i = 0; i < KEYS; i++)
            if (first_of_section(i))
                put_section(file, keys[i][0], round); // Round 0 has only defaults.
        fclose(file);

        settings_init();
        settings_load();
        printf("== %d\n", round);
        show();
        if (round % 20 == 1) {
            settings_put_osd_element(&g_setting.osd.element[round % OSD_GOGGLE_NUM], "vlq");
            settings_put_bool("fans", "auto", round & 2);
            printf("%d %d\n", settings_get_bool("fans", "auto", true), hdzero_effective_bw());
        }
        file = fopen(SETTING_INI, "r");
        for (int c; round % 16 < 2 && (c = fgetc(file)) != EOF;)
            putchar(c);
        fclose(file);
    }
    settings_reset();
    settings_load(); // Not the passwords: they are random now.
    printf("%d %d\n", g_setting.scan.channel, g_setting.record.live_audio_volume);
    unlink(SETTING_INI);
    return chdir("/") || rmdir(folder);
}
