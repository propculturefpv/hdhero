// The sweep tunes by frequency, not from the channel table. Check the formula
// against every entry of the table, then a whole sweep against a fake tuner.
#include <assert.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "core/app_state.h"
#include "core/common.hh"
#include "core/scan_core.h"
#include "core/settings.h"
#include "core/spectrum.h"
#include "driver/gpadc.h"
#include "driver/i2c.h"
#include "driver/rtc6715.h"

setting_t g_setting;
app_state_t g_app_state;
source_info_t g_source_info;

const uint16_t scan_analog_idx_to_mhz[48] = {
#include "channels.inc"
};

static uint32_t reg[2]; // last value written to synthesiser registers 0 and 1
static uint8_t spi[5];
static int keepalives;

int i2c_write(int bus, uint8_t dev, uint8_t addr, uint8_t val) {
    (void)bus, (void)dev;
    if (addr >= 0xb1 && addr <= 0xb4)
        spi[addr - 0xb0] = val;
    if (addr == 0xb0 && spi[1] < 2)
        reg[spi[1]] = spi[2] | spi[3] << 8 | spi[4] << 16;
    return 0;
}
void DM5680_InternalAnalog_Power(uint8_t on) { (void)on; }
void gpadc_on(uint8_t on) { (void)on; }
int gpdac0_get(void) { return -1; }
int gpadc_fast_init(void) { return 0; }
int gpdac0_get_fast(void) {
    return reg[1] == rtc6715_freq_to_reg(5733) ? 2000 : 500;
}
void scan_core_notify_analog_powered_on(void) { keepalives++; }
int log_printf(const char *file, const char *func, int line, const int level, const char *fmt, ...) {
    return 0;
}

int main(void) {
    for (int ch = 0; ch < 48; ch++) {
        rtc6715.set_ch(ch);
        const uint32_t from_table = reg[1];
        rtc6715_tune_fast(scan_analog_idx_to_mhz[ch], 0);
        if (reg[1] != from_table) {
            printf("channel %d, %u MHz: table 0x%x, formula 0x%x\n", ch,
                   scan_analog_idx_to_mhz[ch], from_table, reg[1]);
            return 1;
        }
    }

    g_setting.source.analog_channel = 33; // R1
    reg[0] = 0;
    spectrum_start(5000, 6000, 3); // clamped to the tuner, step rounded to 2
    static spectrum_t s;
    for (int i = 0; i < 500 && s.sweeps < 1; i++) {
        usleep(20000);
        spectrum_get(&s);
    }
    assert(s.sweeps >= 1 && s.running);
    assert(s.start_mhz == RTC6715_FREQ_MIN_MHZ && s.stop_mhz == RTC6715_FREQ_MAX_MHZ && s.step_mhz == 2);
    assert(reg[0] == 0x08);
    int best = 0;
    for (int i = 0; i < s.bin_count; i++)
        if (s.bins[i].rssi_mv > s.bins[best].rssi_mv)
            best = i;
    assert(s.bins[best].freq_mhz == 5733);
    assert(keepalives >= s.bin_count);

    char name[4];
    spectrum_channel_name(spectrum_nearest_channel(5733), name, sizeof(name));
    assert(!strcmp(name, "R3") || !strcmp(name, "B1"));
    assert(spectrum_nearest_channel(5340) == -1);

    spectrum_stop();
    assert(!spectrum_is_running());
    assert(reg[1] == 0x281d); // back on R1
    puts("spectrum: ok");
    return 0;
}
