// A low battery warning can be silenced, but it always returns at critical.
#include <assert.h>
#include <stdbool.h>
#include <stdio.h>

#include "core/battery.h"
#include "core/settings.h"

setting_t g_setting;
static uint32_t now = 1;
uint32_t time_s() { return now; }
int read_voltage() { return 0; }

static void cell(int mv) { g_battery.voltage = mv * g_battery.type; }

static void check(setting_power_warning_type_t type, int low, int critical) {
    g_setting.power.warning_type = type;
    cell(4100);
    now += 1000;
    assert(!battery_alert_active() && !battery_alert_ack() && !battery_alert_notice());

    cell(low);
    assert(battery_alert_active() && battery_alert_ack() && !battery_alert_active());
    assert(battery_alert_notice());
    assert(!battery_alert_ack()); // The next click does its usual job.
    now += 5;
    assert(!battery_alert_notice());

    cell(low + 80); // Throttle down, throttle up: still the same pack.
    assert(!battery_alert_active());
    now += 3600;
    cell(low);
    assert(!battery_alert_active());

    cell(critical); // It comes back, and will not stay quiet.
    assert(battery_alert_active() && battery_alert_ack() && !battery_alert_active());
    now += 59;
    assert(!battery_alert_active());
    now += 1;
    assert(battery_alert_active());

    cell(4100); // A new pack warns again.
    assert(!battery_alert_active());
    cell(low);
    assert(battery_alert_active());
}

int main(void) {
    g_battery.type = 4;
    g_setting.power.voltage = 3500;
    g_setting.power.warning_voltage_gradual = 3800;
    check(SETTING_POWER_WARNING_TYPE_BEEP, 3450, 3300);
    check(SETTING_POWER_WARNING_TYPE_VISUAL, 3450, 3300);
    check(SETTING_POWER_WARNING_TYPE_BOTH, 3450, 3300);
    check(SETTING_POWER_WARNING_TYPE_GRADUAL, 3650, 3500);
    cell(3780); // The mildest gradual stage is only a colour, never an alert.
    assert(!battery_alert_active());
    puts("battery alert: silence, return at critical, snooze and new pack passed");
    return 0;
}
