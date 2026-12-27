#pragma once

#ifdef __cplusplus
extern "C" {
#endif
#include <stdbool.h>
#include <stdint.h>
typedef struct {
    void (*init)(bool power_on, bool audio_on);
    void (*set_ch)(int ch);
    int rssi;
} rtc6715_t;

extern void *thread_rtc6715_rssi(void *ptr);

// Defined in rtc6715.c under HDZBOXPRO || HDZGOGGLE2.
// Returns GPADC voltage in mV, or the last valid reading if GPADC returns -1.
int rtc6715_get_rssi(void);

extern rtc6715_t rtc6715;

#if defined(HDZBOXPRO) || defined(HDZGOGGLE2)
// Tuning limits as used here. The register only resolves even megahertz.
#define RTC6715_FREQ_MIN_MHZ  5325
#define RTC6715_FREQ_MAX_MHZ  5945
#define RTC6715_FREQ_STEP_MHZ 2

// The value for synthesiser register 0x01.
uint32_t rtc6715_freq_to_reg(uint16_t freq_mhz);

// For sweeps: prepare once, then retune by writing only register 0x01 and wait
// settle_us. set_ch() waits 10 ms per write, which would dominate a sweep.
void rtc6715_tune_prepare(void);
void rtc6715_tune_fast(uint16_t freq_mhz, uint32_t settle_us);
#endif
#ifdef __cplusplus
}
#endif
