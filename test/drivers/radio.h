#pragma once
#include <stdint.h>

// The two DM6302, behind registers 0x90 to 0x9f of the FPGA.
static struct {
    int bands, silent, busy, first;
    uint8_t memory[12][128];
} chips[2];
static uint8_t bridge[7];
static int seed;
static uint32_t chip_register(int chip, int page, int address) {
    const uint32_t sent = bridge[3] | bridge[4] << 8 | bridge[5] << 16;
    static uint32_t request[2];
    if (page == 6 && address == 0xff0)
        return chips[chip].silent ? 0 : 0x18;
    if (page == 3 && address == 0x7d4) {
        request[chip] = sent;
        return chips[chip].busy;
    }
    if (page == 3 && address == 0x7d8)
        return 0xabcdef00u | chips[chip].memory[request[chip] >> 11 & 15][request[chip] >> 4 & 127];
    return (uint32_t)(address * 2654435761u ^ chip * 0x5a5a5a5a) + seed;
}
static void on_write(int port, int device, int reg, int value) {
    if (port == 2 && device == 0x64 && reg >= 0x91 && reg <= 0x96)
        bridge[reg - 0x90] = value;
}
// What registers of the FPGA read as.
static int fixed[256];
static int on_read(int port, int device, int reg) {
    if (port == 2 && device == 0x64 && reg >= 0x98 && reg <= 0x9f)
        return chip_register(reg >= 0x9c, bridge[2] >> 4, bridge[1] | (bridge[2] & 15) << 8) >> (reg & 3) * 8 & 0xff;
    return port == 2 && device == 0x64 ? fixed[reg] : -1;
}

static void put(int chip, int block, int offset, uint32_t value, int size) {
    for (int i = 0; i < size; i++)
        chips[chip].memory[block][offset + i] = value >> i * 8;
}
static void fill_chips(int bands, int good_band) {
    for (int chip = 0; chip < 2; chip++) {
        for (int i = 0; i < (int)sizeof(chips[chip].memory); i++)
            ((uint8_t *)chips[chip].memory)[i] = i * 37 + chip * 11 + 5;
        chips[chip].silent = chips[chip].busy = 0;
        put(chip, 0, 66, bands, 2);
        for (int band = 0; band < bands && band < 10; band++)
            for (int rx = 0; rx < 2; rx++) {
                put(chip, band + 2, rx * 64, band == good_band ? 5100 : 2400, 2);
                put(chip, band + 2, rx * 64 + 2, band == good_band ? 5950 : 2500, 2);
            }
    }
}
