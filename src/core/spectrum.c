#include "spectrum.h"

#if defined(HDZBOXPRO) || defined(HDZGOGGLE2)

#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <log/log.h>

#include "core/scan_core.h"
#include "core/settings.h"
#include "driver/gpadc.h"
#include "driver/rtc6715.h"
#include "util/time.h"

// Time allowed for the synthesiser to settle and the RSSI detector to follow
// after a retune. The driver's normal tuning path waits 10ms per register
// write, which would put a full sweep well over a second; a sweep only needs
// the detector to be valid, not a locked video carrier.
#define SPECTRUM_SETTLE_US 2000

// Averaged per bin to keep the trace from shimmering. Cheap on the mapped ADC
// path, so this is only worth reducing if the fallback path is in use.
#define SPECTRUM_SAMPLES 2

static spectrum_t state;
static pthread_mutex_t state_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_t sweep_thread;
static atomic_bool sweep_run = false;
static bool thread_valid = false;

uint16_t spectrum_channel_freq(int index) {
    if (index < 0 || index >= SPECTRUM_CHANNEL_COUNT) {
        return 0;
    }
    return scan_analog_idx_to_mhz[index];
}

int spectrum_nearest_channel(uint16_t freq_mhz) {
    int best = -1;
    int best_delta = 11;

    for (int i = 0; i < SPECTRUM_CHANNEL_COUNT; i++) {
        int delta = (int)scan_analog_idx_to_mhz[i] - (int)freq_mhz;
        if (delta < 0) {
            delta = -delta;
        }
        if (delta < best_delta) {
            best_delta = delta;
            best = i;
        }
    }

    return best;
}

void spectrum_channel_name(int index, char *buf, unsigned int len) {
    static const char bands[] = "ABEFRL";

    if (buf == NULL || len < 3) {
        return;
    }

    if (index < 0 || index >= SPECTRUM_CHANNEL_COUNT) {
        buf[0] = '\0';
        return;
    }

    buf[0] = bands[index / 8];
    buf[1] = (char)('1' + (index % 8));
    buf[2] = '\0';
}

static int sample_mv(bool fast, uint16_t freq_mhz) {
#ifdef EMULATOR_BUILD
    // No receiver here: draw two carriers so the page can be checked.
    (void)fast;
    const int d1 = abs((int)freq_mhz - 5658), d2 = abs((int)freq_mhz - 5800);
    return 500 + (d1 < 20 ? 40 * (20 - d1) : 0) + (d2 < 14 ? 35 * (14 - d2) : 0);
#endif
    (void)freq_mhz;
    int raw = fast ? gpdac0_get_fast() : gpdac0_get();

    if (raw < 0) {
        return -1;
    }

    return 3300 * raw / 4096;
}

static void *spectrum_sweep(void *arg) {
    (void)arg;

    // Register 0x00 selects the synthesiser divider and never changes while
    // sweeping, so it is written once here instead of on every retune.
    rtc6715_tune_prepare();

    while (sweep_run) {
        uint32_t started = time_ms();
        uint16_t count = state.bin_count;

        for (uint16_t i = 0; i < count && sweep_run; i++) {
            uint16_t freq = state.bins[i].freq_mhz;

            // The scan code powers the tuner off five seconds after its last
            // use; this is a use.
            scan_core_notify_analog_powered_on();
            rtc6715_tune_fast(freq, SPECTRUM_SETTLE_US);

            int total = 0;
            int taken = 0;
            for (int s = 0; s < SPECTRUM_SAMPLES; s++) {
                int mv = sample_mv(state.fast_adc, freq);
                if (mv >= 0) {
                    total += mv;
                    taken++;
                }
            }

            if (taken == 0) {
                continue;
            }

            uint16_t mv = (uint16_t)(total / taken);

            pthread_mutex_lock(&state_mutex);
            state.bins[i].rssi_mv = mv;
            if (mv > state.bins[i].peak_mv) {
                state.bins[i].peak_mv = mv;
            }
            pthread_mutex_unlock(&state_mutex);
        }

        if (!sweep_run) {
            break;
        }

        pthread_mutex_lock(&state_mutex);
        state.sweep_ms = time_ms() - started;
        state.sweeps++;
        pthread_mutex_unlock(&state_mutex);
    }

    return NULL;
}

void spectrum_start(uint16_t start_mhz, uint16_t stop_mhz, uint16_t step_mhz) {
    if (sweep_run) {
        spectrum_stop();
    }

    if (start_mhz < RTC6715_FREQ_MIN_MHZ) {
        start_mhz = RTC6715_FREQ_MIN_MHZ;
    }
    if (stop_mhz > RTC6715_FREQ_MAX_MHZ) {
        stop_mhz = RTC6715_FREQ_MAX_MHZ;
    }
    if (stop_mhz <= start_mhz) {
        stop_mhz = start_mhz + RTC6715_FREQ_STEP_MHZ;
    }

    step_mhz -= step_mhz % RTC6715_FREQ_STEP_MHZ;
    if (step_mhz < RTC6715_FREQ_STEP_MHZ) {
        step_mhz = RTC6715_FREQ_STEP_MHZ;
    }

    uint16_t count = (uint16_t)((stop_mhz - start_mhz) / step_mhz) + 1;
    if (count > SPECTRUM_MAX_BINS) {
        count = SPECTRUM_MAX_BINS;
    }

    pthread_mutex_lock(&state_mutex);
    memset(&state, 0, sizeof(state));
    state.start_mhz = start_mhz;
    state.step_mhz = step_mhz;
    state.bin_count = count;
    state.stop_mhz = (uint16_t)(start_mhz + (count - 1) * step_mhz);
    state.fast_adc = gpadc_fast_init() == 0;
    state.running = true;
    for (uint16_t i = 0; i < count; i++) {
        state.bins[i].freq_mhz = (uint16_t)(start_mhz + i * step_mhz);
    }
    pthread_mutex_unlock(&state_mutex);

    sweep_run = true;
    if (pthread_create(&sweep_thread, NULL, spectrum_sweep, NULL) != 0) {
        LOGI("spectrum: failed to start sweep thread");
        sweep_run = false;
        pthread_mutex_lock(&state_mutex);
        state.running = false;
        pthread_mutex_unlock(&state_mutex);
        return;
    }

    thread_valid = true;
    LOGI("spectrum: sweeping %d-%dMHz step %d (%d bins, %s adc)",
         state.start_mhz, state.stop_mhz, state.step_mhz, state.bin_count,
         state.fast_adc ? "mapped" : "fallback");
}

void spectrum_stop(void) {
    if (!thread_valid) {
        return;
    }

    sweep_run = false;
    pthread_join(sweep_thread, NULL);
    thread_valid = false;

    pthread_mutex_lock(&state_mutex);
    state.running = false;
    pthread_mutex_unlock(&state_mutex);

    // Hand the receiver back on the channel the user was watching.
    int channel = g_setting.source.analog_channel - 1;
    if (channel >= 0 && channel < SPECTRUM_CHANNEL_COUNT) {
        rtc6715.set_ch(channel);
    }

    LOGI("spectrum: stopped");
}

bool spectrum_is_running(void) {
    return sweep_run;
}

void spectrum_reset_peaks(void) {
    pthread_mutex_lock(&state_mutex);
    for (uint16_t i = 0; i < state.bin_count; i++) {
        state.bins[i].peak_mv = 0;
    }
    pthread_mutex_unlock(&state_mutex);
}

void spectrum_get(spectrum_t *out) {
    if (out == NULL) {
        return;
    }

    pthread_mutex_lock(&state_mutex);
    memcpy(out, &state, sizeof(*out));
    pthread_mutex_unlock(&state_mutex);
}

#endif
