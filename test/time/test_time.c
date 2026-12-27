// Timers must not notice when someone sets the clock.
#include "util/time.h"

#include <assert.h>
#include <stdio.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

static long jump;

int gettimeofday(struct timeval *restrict tv, void *restrict tz) {
    (void)tz;
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    tv->tv_sec = 1000000 + now.tv_sec + jump;
    tv->tv_usec = now.tv_nsec / 1000;
    return 0;
}

int main(void) {
    uint32_t ms = time_ms(), s = time_s();
    assert(s != 0);
    jump = 86400 * 365; // A backpack sends the real date.
    assert(time_ms() - ms < 5000 && time_s() - s < 5);
    jump = -3600; // The pilot turns the clock back.
    assert(time_ms() - ms < 5000 && time_s() - s < 5);
    usleep(1100 * 1000);
    assert(time_ms() - ms >= 1100 && time_s() - s >= 1);
    puts("timers: unaffected by clock changes, and still running");
    return 0;
}
