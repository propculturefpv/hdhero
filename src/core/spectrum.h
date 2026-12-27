#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdbool.h>
#include <stdint.h>

#if defined(HDZBOXPRO) || defined(HDZGOGGLE2)

// 5325..5945MHz at the synthesiser's 2MHz resolution needs 311 bins.
#define SPECTRUM_MAX_BINS 320

#define SPECTRUM_CHANNEL_COUNT 48

typedef struct {
    uint16_t freq_mhz;
    uint16_t rssi_mv;
    uint16_t peak_mv;
} spectrum_bin_t;

typedef struct {
    uint16_t start_mhz;
    uint16_t stop_mhz;
    uint16_t step_mhz;
    uint16_t bin_count;
    uint32_t sweeps;   // completed sweeps since the run started
    uint32_t sweep_ms; // duration of the last completed sweep
    bool fast_adc;     // false means the slow awr fallback is in use
    bool running;
    spectrum_bin_t bins[SPECTRUM_MAX_BINS];
} spectrum_t;

// Take over the analog receiver and sweep it in a background thread until
// spectrum_stop(). Range is clamped to what the synthesiser can reach and step
// is rounded to a multiple of RTC6715_FREQ_STEP_MHZ.
void spectrum_start(uint16_t start_mhz, uint16_t stop_mhz, uint16_t step_mhz);

// Stop the sweep, wait for the thread to leave the receiver alone, and retune
// to the channel the user had selected.
void spectrum_stop(void);

bool spectrum_is_running(void);
void spectrum_reset_peaks(void);

// Copy the current sweep state. Safe to call from the UI thread.
void spectrum_get(spectrum_t *out);

// Centre frequency of channel index 0..47, ordered as the driver's table
// (A1..A8, B1..B8, E1..E8, F1..F8, R1..R8, L1..L8).
uint16_t spectrum_channel_freq(int index);

// Nearest channel to a frequency, or -1 if nothing is within 10MHz.
int spectrum_nearest_channel(uint16_t freq_mhz);

// Writes a name like "F2" into buf.
void spectrum_channel_name(int index, char *buf, unsigned int len);

#endif

#ifdef __cplusplus
}
#endif
