#pragma once

// A card that fails or drops off the bus can leave every write failing while
// the recorder still looks busy. A single error can pass; a run of them cannot.
#include <stdbool.h>
#include <stdint.h>

#define WRITE_FAIL_LIMIT_MS 2000

typedef struct {
    bool failing;
    uint32_t since_ms;
} WriteHealth_t;

static inline void write_health_reset(WriteHealth_t *health) {
    health->failing = false;
}

// Report one write. Returns true once writes have failed for the whole limit.
static inline bool write_health_report(WriteHealth_t *health, bool ok, uint32_t now_ms) {
    if (ok) {
        health->failing = false;
        return false;
    }
    if (!health->failing) {
        health->failing = true;
        health->since_ms = now_ms;
    }
    return now_ms - health->since_ms >= WRITE_FAIL_LIMIT_MS;
}
