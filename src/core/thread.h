#pragma once

#ifdef __cplusplus
extern "C" {
#endif

// Called once when it is known whether there is an SD card, and later for each
// card that is put in.
extern void (*sdcard_ready_cb)(void);

int create_threads();

#ifdef __cplusplus
}
#endif
