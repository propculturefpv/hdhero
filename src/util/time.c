#include "time.h"

#include <time.h>

// The clock can jump: the pilot sets it, and an ELRS backpack can too. Timers
// here count from the kernel's steady clock instead.
static uint64_t monotonic_ms(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (uint64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

uint32_t time_ms() {
    static uint64_t start_ms = 0;
    const uint64_t now_ms = monotonic_ms();
    if (start_ms == 0) {
        start_ms = now_ms;
    }

    return now_ms - start_ms;
}

uint32_t time_s() {
    return monotonic_ms() / 1000 + 1;
}
