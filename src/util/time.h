#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdint.h>

// Neither follows changes to the date or time.
uint32_t time_ms(); // Since the first call.
uint32_t time_s();  // Since boot. Never 0, so 0 can mean "not set".

#ifdef __cplusplus
}
#endif
