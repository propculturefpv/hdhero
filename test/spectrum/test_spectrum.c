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
#include "goggles.h"

setting_t g_setting;
app_state_t g_app_state;
source_info_t g_source_info;

const uint16_t scan_analog_idx_to_mhz[48] = {
#include "channels.inc"
};

static uint32_t reg[2]; // last value written to synthesiser registers 0 and 1
static uint8_t spi[5];
static int keepalives;

static void on_write(int port, int device, int addr, int val) {
    assert(port == 2 && device == 0x64);
    if (addr >= 0xb1 && addr <= 0xb4)
        spi[addr - 0xb0] = val;
    if (addr == 0xb0 && spi[1] < 2)
        reg[spi[1]] = spi[2] | spi[3] << 8 | spi[4] << 16;
    // The strength of the signal, as the tool "awr" prints it.
    const int strength = reg[1] == rtc6715_freq_to_reg(5733) ? 2000 : 500;
    char text[40];
    snprintf(text, sizeof(text), "read 0x05070080:0x%08x\n", strength);
    set_file("/tmp/adc0", text);
}
void scan_core_notify_analog_powered_on(void) { keepalives++; }

int main(void) {
    tracing = false;
    written = on_write;
    iic_init();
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
        pause_ms(20);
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
