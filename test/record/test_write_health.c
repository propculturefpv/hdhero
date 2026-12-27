#include "../../src/record/write_health.h"

#include <assert.h>
#include <stdio.h>

int main(void) {
    WriteHealth_t health = {0};
    uint32_t t = 0xffffff00u; // The tick counter wraps after 49 days.
    assert(!write_health_report(&health, true, t));
    assert(!write_health_report(&health, false, t));
    assert(!write_health_report(&health, false, t + 1999));
    assert(!write_health_report(&health, true, t + 2000)); // One good write clears it.
    assert(!write_health_report(&health, false, t + 2100));
    assert(!write_health_report(&health, false, t + 4099));
    assert(write_health_report(&health, false, t + 4100));
    write_health_reset(&health);
    assert(!write_health_report(&health, false, t + 9000));
    puts("write health: single errors pass, two seconds of them do not");
    return 0;
}
