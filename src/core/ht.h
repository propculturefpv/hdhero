#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#define DEG_TO_RAD 0.017453295199

#define CALIBRATION_BCNT   8 // calibartion loop cnt = (1<<CALIBRATION_BCNT)

// Motion-detect threshold on summed squared raw-LSB gyro deltas (OLED auto-off).
// Scales with the square of the gyro range factor: tracks the ±1000 dps range
// (was 3000 at ±2000 dps; halving the range doubles LSB, so diff scales ×4).
#define MOTION_GYRO_THR    12000
#define MOTION_DUR_1MINUTE 60
#define DISPLAY_SLEEP_WARN_S 15 // How long before dimming the warning shows.

#include <stdint.h>

// The message to show before the idle display turns off, or NULL.
const char *display_sleep_notice(void);
void ht_init();
void ht_enable();
void ht_disable();
void ht_detect_motion();
void ht_calibrate();
void ht_set_maxangle(int angle);
void ht_set_alarm_angle();
void ht_set_center_position();
int16_t *ht_get_channels();
void head_alarm_init();

float ht_get_pan_angle(void);
float ht_get_tilt_angle(void);

#ifdef __cplusplus
}
#endif
