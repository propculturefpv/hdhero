// Settings from the official firmware and Ripples carry over, a missing or
// damaged file still gives sane values, and no goggle keeps a shared password.
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "core/dvr.h"
#include <log/log.h>

#include "core/settings.h"
#include "lang/language.h"
#include "ui/page_common.h"

int log_printf(const char *file, const char *func, int line, const int level, const char *fmt, ...) { return 0; }
void log_line(const char *file, const char *func, int line, int level, const char *text) {}
bool log_file_open(const char *path) { return false; }
void dvr_trace_set_enabled(bool enabled) {}

static void boot(const char *contents) {
    unlink(SETTING_INI);
    if (contents) {
        FILE *f = fopen(SETTING_INI, "w");
        fputs(contents, f);
        fclose(f);
    }
    memset(&g_setting, 0xA5, sizeof(g_setting));
    settings_init();
    settings_load();
}

static void check_password(const char *password) {
    assert(strlen(password) == WIFI_GENERATED_LEN);
    assert(strcmp(password, WIFI_SHARED_PASSWD));
}

// Everything the menu shows or the hardware is given must be in range.
static void check_sane(void) {
    const setting_t *d = &g_setting_defaults;
    assert(g_setting.fans.top_speed == d->fans.top_speed);
    assert(g_setting.power.voltage == d->power.voltage);
    assert(g_setting.power.cell_count == d->power.cell_count);
    assert(g_setting.power.warning_type == d->power.warning_type);
    assert(g_setting.image.oled == d->image.oled);
    assert(g_setting.image.auto_off == d->image.auto_off);
    assert(g_setting.scan.channel == d->scan.channel);
    assert(g_setting.inputs.left_click == d->inputs.left_click);
    assert(g_setting.inputs.roller == d->inputs.roller);
    assert(g_setting.wifi.mode == d->wifi.mode);
    assert(g_setting.wifi.rf_channel == d->wifi.rf_channel);
    assert(g_setting.language.lang == d->language.lang);
    assert(g_setting.osd.element[OSD_GOGGLE_CHANNEL].position.mode_16_9.x ==
           d->osd.element[OSD_GOGGLE_CHANNEL].position.mode_16_9.x);
    assert(!g_setting.wifi.enable && !g_setting.wifi.ssh);
}

int main(void) {
    char dir[] = "/tmp/settings-XXXXXX";
    assert(mkdtemp(dir) && !chdir(dir));

    // First boot.
    boot(NULL);
    check_sane();
    check_password(g_setting.wifi.passwd[WIFI_MODE_AP]);
    check_password(g_setting.wifi.root_pw);
    assert(strcmp(g_setting.wifi.passwd[WIFI_MODE_AP], g_setting.wifi.root_pw));

    // The password stays the same on later boots, and differs between goggles.
    char first[WIFI_PASSWD_MAX];
    strcpy(first, g_setting.wifi.passwd[WIFI_MODE_AP]);
    settings_init();
    settings_load();
    assert(!strcmp(first, g_setting.wifi.passwd[WIFI_MODE_AP]));
    boot(NULL);
    assert(strcmp(first, g_setting.wifi.passwd[WIFI_MODE_AP]));

    // Official firmware, Wi-Fi never used: the shared password was written by
    // the firmware, not by the pilot. Everything else is theirs.
    boot("[settings]\nfile_version=1\n[scan]\nchannel=7\n[image]\noled=3\nbrightness=50\nauto_off=4\n"
         "[power]\nexternal_analog_power_auto=0\nvoltage_mv=3300\n[inputs]\nleft_click=2\n"
         "[record]\nformat_ts=false\nosd=false\n"
         "[wifi]\nenable=false\nap_ssid=Mine\nap_passwd=divimath\nroot_pw=divimath\nssh=false\n");
    assert(g_setting.scan.channel == 7 && g_setting.image.oled == 3 && g_setting.image.auto_off == 4);
    assert(g_setting.image.hdzero.brightness == 50 && g_setting.image.analog.brightness == 50);
    assert(!g_setting.power.power_ana && g_setting.power.voltage == 3300);
    assert(g_setting.inputs.left_click == 2 && !g_setting.record.format_ts && !g_setting.record.osd);
    assert(!strcmp(g_setting.wifi.ssid[WIFI_MODE_AP], "Mine"));
    check_password(g_setting.wifi.passwd[WIFI_MODE_AP]);
    check_password(g_setting.wifi.root_pw);

    // Ripples uses another name for analog power, which wins if both are there.
    boot("[settings]\nfile_version=1\n[power]\nexternal_analog_power_auto=0\npower_ana_rx=1\n");
    assert(g_setting.power.power_ana);

    // Passwords somebody chose, and services that are in use, are left alone.
    boot("[settings]\nfile_version=1\n[wifi]\nap_passwd=my own one\nroot_pw=another one\n");
    assert(!strcmp(g_setting.wifi.passwd[WIFI_MODE_AP], "my own one"));
    assert(!strcmp(g_setting.wifi.root_pw, "another one"));
    boot("[settings]\nfile_version=1\n[wifi]\nenable=true\nssh=true\nap_passwd=divimath\nroot_pw=divimath\n");
    assert(!strcmp(g_setting.wifi.passwd[WIFI_MODE_AP], WIFI_SHARED_PASSWD));
    assert(!strcmp(g_setting.wifi.root_pw, WIFI_SHARED_PASSWD) && g_setting.wifi.ssh);

    // The web page is off until the pilot turns it on, also after an update from a
    // version without one. What they chose stays.
    assert(!g_setting.wifi.web);
    boot("[settings]\nfile_version=1\n[wifi]\nweb=true\n");
    assert(g_setting.wifi.web);
    boot("[settings]\nfile_version=1\n[wifi]\nweb=false\n");
    assert(!g_setting.wifi.web);
    boot(NULL);
    assert(!g_setting.wifi.web);

    // Out of range everywhere.
    const char *numbers[] = {"-1", "99999", "4294967295", "99999999999999999999"};
    for (size_t i = 0; i < sizeof(numbers) / sizeof(numbers[0]); i++) {
        char ini[2048];
        const char *n = numbers[i];
        snprintf(ini, sizeof(ini),
                 "[settings]\nfile_version=1\n[fans]\ntop_speed=%s\n[scan]\nchannel=%s\n"
                 "[power]\nvoltage_mv=%s\nwarning_type=%s\ncell_count=%s\n[image]\noled=%s\nauto_off=%s\n"
                 "[inputs]\nroller=%s\nleft_click=%s\n[wifi]\nmode=%s\nrf_channel=%s\n[language]\nlang=%s\n"
                 "[osd]\nelement_channel_pos_16_9_x=%s\n", n, n, n, n, n, n, n, n, n, n, n, n, n);
        boot(ini);
        check_sane();
    }

    // The channels of a band. Numbers are not cut down to a byte first.
    const struct { long band, scan, analog; int band_is, scan_is, analog_is; } channels[] = {
        {0, 2, -1, 0, 2, 33}, {0, 2, 0, 0, 2, 33}, {0, 2, 49, 0, 2, 33}, {0, 2, 257, 0, 2, 33}, {0, 2, 65537, 0, 2, 33},
        {-1, 12, 48, 0, 12, 48}, {2, 12, 48, 0, 12, 48}, {256, 12, 48, 0, 12, 48}, {257, 12, 48, 0, 12, 48},
        {1, -1, 1, 1, 1, 1}, {1, 0, 1, 1, 1, 1}, {1, 9, 1, 1, 1, 1}, {1, 257, 1, 1, 1, 1}, {1, 65537, 1, 1, 1, 1},
        {1, 8, 1, 1, 8, 1},
    };
    for (size_t i = 0; i < sizeof(channels) / sizeof(channels[0]); i++) {
        char ini[200];
        snprintf(ini, sizeof(ini), "[settings]\nfile_version=1\n[scan]\nchannel=%ld\n[source]\nhdzero_band=%ld\nanalog_channel=%ld\n",
                 channels[i].scan, channels[i].band, channels[i].analog);
        boot(ini);
        assert(g_setting.source.hdzero_band == channels[i].band_is && g_setting.scan.channel == channels[i].scan_is);
        assert(g_setting.source.analog_channel == channels[i].analog_is);
    }

    // Cut short, empty, and not text at all.
    boot("");
    check_sane();
    boot("[settings]\nfile_version=1\n[wi");
    check_sane();
    srand(1);
    for (int round = 0; round < 200; round++) {
        FILE *f = fopen(SETTING_INI, "wb");
        for (int i = rand() % 6000; i > 0; i--) fputc(rand(), f);
        fclose(f);
        settings_init();
        settings_load();
        check_sane();
        check_password(g_setting.wifi.passwd[WIFI_MODE_AP]);
    }

    unlink(SETTING_INI);
    assert(!chdir("/") && !rmdir(dir));
    puts("settings: first boot, migration, passwords and damaged files passed");
    return 0;
}
