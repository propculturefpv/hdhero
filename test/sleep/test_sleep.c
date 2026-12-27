// Sleeping goggles beep every 20 seconds, and nothing uses the receiver. That
// the beeps do not depend on the pace of the main loop is tested in
// rust/app/src/sleep.rs.
#include <assert.h>
#include <stdio.h>

#include "../drivers/goggles.h"
#include "core/app_state.h"
#include "core/common.hh"
#include "core/dvr.h"
#include "core/input_device.h"
#include "core/settings.h"
#include "core/sleep_mode.h"
#include "core/spectrum.h"
#include "driver/beep.h"
#include "driver/gpio.h"
#include "driver/i2c.h"

// The rest of the app.
setting_t g_setting;
app_state_t g_app_state;
source_info_t g_source_info;
const uint16_t scan_analog_idx_to_mhz[48];
void scan_core_notify_analog_powered_on(void) {}
void app_state_push(app_state_t state) { g_app_state = state; }
void app_switch_to_menu() {}
void app_exit_menu() {}
void submenu_exit() {}
bool dvr_defer_transition(void (*resume)(uintptr_t), uintptr_t argument) { return false; }
void dvr_update_vi_conf(video_resolution_t fmt) {}

static int beeps;
static void on_pin(int number, bool high) { beeps += number == GPIO_BEEP && high; }

// The beeps when the main loop comes by after this many seconds.
static int beeps_after(long seconds) {
    beeps = 0;
    skip_time(seconds);
    sleep_reminder();
    pause_ms(50); // The beeper has a thread of its own.
    return beeps;
}

int main(void) {
    tracing = false;
    pin = on_pin;
    iic_init();
    beep_init();
    pause_ms(50);

    assert(beeps_after(100) == 0); // Awake.
    go_sleep();
    assert(isSleeping && g_app_state == APP_STATE_SLEEP);
    assert(beeps_after(19) == 0); // Not at once.
    for (int i = 0; i < 3; i++) {
        assert(beeps_after(i ? 20 : 1) == 1);
        assert(beeps_after(0) == 0);
    }
    wake_up();
    assert(!isSleeping && beeps_after(100) == 0);
    go_sleep(); // The interval starts over.
    assert(beeps_after(19) == 0 && beeps_after(1) == 1);
    wake_up();

    // Sleep can be entered from the Spectrum page.
    spectrum_start(5700, 5800, 2);
    assert(spectrum_is_running());
    go_sleep();
    assert(!spectrum_is_running());
    puts("sleep: beeps and the end of a sweep passed");
    return 0;
}
