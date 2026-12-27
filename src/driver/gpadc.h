#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdint.h>

#define GPADC_INIT "/mnt/app/script/set_gpadc.sh"
#define ADC0_FILE  "/tmp/adc0"

void gpadc_init();
void gpadc_on(uint8_t is_on);
int gpdac0_get();

// Map the GPADC data register through /dev/mem so a sample costs a memory read
// instead of forking the awr helper. Returns 0 on success. Falling back is
// safe: gpdac0_get_fast() just calls gpdac0_get() when the map is unavailable.
int gpadc_fast_init(void);
int gpdac0_get_fast(void);

#ifdef __cplusplus
}
#endif
