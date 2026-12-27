// The rest of the app, as far as sources and channels are concerned. Every call
// is printed, with a star if the mutex of LVGL is held. A test of the recording
// control defines OWN_DVR and brings the real one, and OWN_OSD does the same for
// what is drawn over the video.
#pragma once
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "../drivers/goggles.h"
#include "core/app_state.h"
#include "core/battery.h"
#include "core/common.hh"
#include "core/dvr.h"
#include "core/input_device.h"
#include "core/msp_displayport.h"
#include "core/osd.h"
#include "core/scan_core.h"
#include "core/settings.h"
#include "core/spectrum.h"
#include "core/telemetry_srt.h"
#include "core/thread.h"
#include "driver/dm5680.h"
#include "driver/dm6302.h"
#include "driver/hardware.h"
#include "driver/it66121.h"
#include "driver/nct75.h"
#include "driver/rtc6715.h"
#include "driver/screen.h"
#include "ui/page_fans.h"
#include "ui/page_imagesettings.h"
#include "ui/page_scannow.h"
#include "ui/page_storage.h"
#include "ui/ui_image_setting.h"
#include "ui/ui_main_menu.h"
#include "ui/ui_porting.h"
#include "util/sdcard.h"

pthread_mutex_t lvgl_mutex = PTHREAD_MUTEX_INITIALIZER;
source_info_t g_source_info;
#ifndef OWN_DVR
dvr_atomic_bool dvr_is_recording, record_pending;
#endif
#ifndef OWN_OSD
uint8_t channel_osd_mode;
#endif
static bool defer;
static void (*go_on)(uintptr_t);
static uintptr_t go_on_with;

static void call(const char *format, ...) {
    bool held = pthread_mutex_trylock(&lvgl_mutex);
    if (!held) pthread_mutex_unlock(&lvgl_mutex);
    va_list args;
    va_start(args, format);
    if (held) putchar('*');
    vprintf(format, args);
    putchar('\n');
    va_end(args);
}

static unsigned state = 1;
static unsigned next(unsigned below) {
    state = state * 1103515245 + 12345;
    return (state >> 16) % below;
}

#ifndef OWN_OSD
void osd_detecting_show(bool on) { call("detecting %d", on); }
#endif
#ifndef OWN_DVR
void dvr_select_audio_source(uint8_t source) { call("audio %d", source); }
void dvr_enable_line_out(bool on) { call("line out %d", on); }
bool dvr_defer_transition(void (*resume)(uintptr_t), uintptr_t argument) {
    call("defer %d %d", resume != NULL, (int)argument);
    go_on = resume;
    go_on_with = argument;
    return defer;
}
int ini_putl(const char *section, const char *key, long value, const char *file) {
    call("save %s %s %ld", section, key, value);
    return 1;
}
#endif
