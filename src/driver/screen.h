#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include "defines.h"
#include <stdbool.h>
#include <stdint.h>

#define MIN_SCREEN_BRIGHTNESS 0
#define MAX_SCREEN_BRIGHTNESS 12

typedef struct {
    void (*start_up)(void);
    void (*display)(bool on);
    void (*brightness)(uint8_t level);
    void (*pattern)(bool enable, uint8_t mode, uint8_t speed);
} screen_t;

extern screen_t screen;

typedef enum {
    SCREEN_INHIBIT_SLEEP = 1u << 0,
    SCREEN_INHIBIT_IDLE = 1u << 1,
    SCREEN_INHIBIT_AUXILIARY = 1u << 2,
} screen_inhibit_reason_t;

// All panel on/off requests pass through this coordinator.  A request can be
// held dark by one or more independent reasons without stopping framebuffer
// rendering or the rest of the application.
void screen_set_inhibited(uint32_t reasons, bool inhibited);
bool screen_inhibit_active(uint32_t reasons);
bool screen_effective_on(void);

// Program the OLED again with the next change of the source, even if its mode
// seems to stay the same.
void screen_vtmg_invalidate(void);

#ifdef __cplusplus
}
#endif
