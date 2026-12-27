// What the recorder is told to record, and what waits for it: a change of source
// goes ahead only once it has stopped, or is gone.
#include "recorder.h"

app_state_t g_app_state = APP_STATE_SLEEP;
bool g_sdcard_enable = true, g_sdcard_ready = true;
bool sdcard_is_full(void) { return false; }
static video_resolution_t test_camera = VR_720P60;
camera_video_t camera_video_snapshot(void) { return (camera_video_t){.mode = test_camera}; }
void Display_Osd(bool enable) {}
uint8_t Display_Osd_Readback(void) { return 0; }

static struct rtc_date current_clock;
static bool clock_valid = true;
void rtc_get_clock(struct rtc_date *rd) { *rd = current_clock; }
int rtc_has_valid_date(struct rtc_date *rd) { return clock_valid ? 0 : -1; }

static int naming_writes;
int ini_putl(const char *section, const char *key, long value, const char *file) {
    naming_writes++; // The pilot's setting is never written here.
    return 1;
}

static bool is_recording(void) { return dvr_is_recording && rec->recording; }
static bool is_stopped(void) { return !dvr_is_recording && !rec->recording && !record_pending; }

// A number in the config that the recorder got.
static int config(const char *section, const char *key) {
    char line[200], wanted[40], found[40] = "";
    FILE *file = fopen(rec->config, "r");
    assert(file);
    snprintf(wanted, sizeof(wanted), "[%s]", section);
    int value = -1;
    while (fgets(line, sizeof(line), file)) {
        line[strcspn(line, "\n")] = '\0';
        if (line[0] == '[') snprintf(found, sizeof(found), "%s", line);
        else if (!strcmp(found, wanted) && !strncmp(line, key, strlen(key)) && line[strlen(key)] == '=')
            value = atoi(line + strlen(key) + 1);
    }
    fclose(file);
    return value;
}

static void check_recording(int expected) {
    setting_record_naming_t preference = g_setting.record.naming;
    int starts = rec->starts;
    dvr_cmd(DVR_START);
    assert(within(3, is_recording) && rec->starts == starts + 1);
    assert(config("record", "naming") == expected);
    assert(g_setting.record.naming == preference);
    assert(naming_writes == 0);
    dvr_cmd(DVR_STOP);
    assert(within(3, is_stopped));
}
static void check_video(int height, int fps) {
    check_recording(SETTING_NAMING_ELRS);
    assert(config("venc", "height") == height && config("venc", "fps") == fps && config("venc", "h265") == 0);
}

static unsigned continued;
static void continue_transition(uintptr_t value) {
    assert(value == 42);
    assert(!dvr_defer_transition(NULL, 0)); // Nested source/menu operations are authorized.
    continued++;
}
static bool went_on(void) {
    static unsigned before;
    dvr_poll();
    return continued != before && (before = continued, true);
}
static bool is_held(void) { return rec->held; }

static void check_deferred_stop(void) {
    dvr_cmd(DVR_START);
    assert(within(3, is_recording));
    rec->held = 0;
    rec->hold = RECORD_PAUSE;
    assert(dvr_defer_transition(continue_transition, 42));
    dvr_poll();
    assert(continued == 0 && dvr_input_blocked());
    assert(within(3, is_held) && within(3, is_stopped));
    assert(!within(1, went_on)); // A record STOP alone is not a live-capture pause ACK.
    assert(!within(18, went_on) && shown("delayed") && dvr_input_blocked()); // Nor is a timeout.
    rec->hold = 0;
    assert(within(3, went_on) && continued == 1 && !dvr_input_blocked() && shown(NULL));
}

// Then let the unpause that its end asks for arrive, or the next one can find the
// recorder still paused.
static bool transition_completes(void) {
    assert(dvr_defer_transition(continue_transition, 42) && dvr_input_blocked());
    bool done = within(12, went_on) && !dvr_input_blocked();
    wait_s(1);
    return done;
}
static pid_t wanted;
static bool connected(void) { return rec->pid == (unsigned)wanted && !shown("does not answer"); }
static bool traced(void) { return rec->trace; }
static bool is_missing(void) { return dvr_cmd(DVR_START), shown("does not answer"); }
void dvr_trace_set_enabled(bool enabled);

static void check_recorder_replaced(pid_t recorder) {
    g_app_state = APP_STATE_VIDEO; // So each resume queues the unpause, as on the goggles.
    dvr_stop_live(), wait_s(1);
    dvr_trace_set_enabled(true);
    assert(within(3, traced));
    dvr_trace_set_enabled(false);
    // Idle in the menu while a storage operation replaces the recorder and its queue.
    int queue = msgget(RECORD_CONTROL_KEY, 0);
    pid_t replaced = recorder;
    wanted = recorder = start_recorder();
    while (msgget(RECORD_CONTROL_KEY, 0) == queue || msgget(RECORD_CONTROL_KEY, 0) < 0) nap();
    end_recorder(replaced);
    assert(transition_completes());
    assert(connected());
    end_recorder(recorder); // No successor: the transition proceeds after the grace.
    assert(transition_completes() && is_missing());
    assert(!record_pending);
    wanted = recorder = start_recorder();
    assert(within(5, connected) && !record_pending);
    // A press deferred as the recorder dies must survive unavailable -> available
    // even when the UI is too busy to poll in between.
    end_recorder(recorder);
    unsigned before = continued;
    assert(dvr_defer_transition(continue_transition, 42));
    wait_s(12); // It is missing by now.
    assert(continued == before && dvr_input_blocked());
    wanted = recorder = start_recorder();
    assert(within(5, connected));
    assert(within(6, went_on) && continued == before + 1);
    end_recorder(recorder);
}

int main(void) {
    const struct rtc_date unset = {.year = 1970, .month = 1, .day = 1};
    const struct rtc_date synced = {.year = 2026, .month = 10, .day = 7, .hour = 12, .min = 30};
    prepare();
    pid_t recorder = start_recorder();
    dvr_init();

    g_setting.record.naming = SETTING_NAMING_DATE;
    current_clock = unset;
    check_recording(SETTING_NAMING_CONTIGUOUS);
    current_clock = synced;
    check_recording(SETTING_NAMING_DATE);

    current_clock = unset; // Losing time must not erase the preference.
    check_recording(SETTING_NAMING_CONTIGUOUS);
    current_clock = synced;
    check_recording(SETTING_NAMING_DATE);

    clock_valid = false;
    check_recording(SETTING_NAMING_CONTIGUOUS);
    clock_valid = true;
    check_recording(SETTING_NAMING_DATE);

    current_clock = unset;
    g_setting.record.naming = SETTING_NAMING_CONTIGUOUS;
    check_recording(SETTING_NAMING_CONTIGUOUS);
    g_setting.record.naming = SETTING_NAMING_ELRS;
    check_recording(SETTING_NAMING_ELRS);

    test_camera = VR_1080P24;
    check_video(1080, 50);
    test_camera = VR_540P90;
    check_video(720, 90);
    g_source_info.source = SOURCE_HDMI_IN;
    g_hw_stat.hdmiin_vtmg = HDMIIN_VTMG_1080P60;
    dvr_update_vi_conf(VR_1080P60);
    check_video(1080, 60);
    assert(config("vi", "fps") == 59);

    // Without a new config there is no recording. Something is in its place.
    char pending[80];
    snprintf(pending, sizeof(pending), "/tmp/hdz-dvr-control/%d/pending.conf", (int)getpid());
    int starts = rec->starts;
    assert(mkdir(pending, 0700) == 0);
    dvr_cmd(DVR_START);
    wait_s(3);
    assert(rec->starts == starts && !dvr_is_recording);
    dvr_cmd(DVR_STOP);
    assert(rmdir(pending) == 0 && within(3, is_stopped));

    check_deferred_stop();
    dvr_stop_live(), wait_s(1);
    current_clock = synced;
    check_recording(SETTING_NAMING_ELRS);
    check_recorder_replaced(recorder);
    clean_up();

    puts("DVR config/naming, encoder modes, failed writes, ACK-gated transitions and recorder replacement passed");
    return 0;
}
