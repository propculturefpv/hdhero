// Recording that ends without being asked: started again, with limits, and shown.
// Runs the real control worker against a stand-in recorder on the real queue.
#include "recorder.h"

app_state_t g_app_state = APP_STATE_VIDEO;
camera_video_t camera_video_snapshot(void) { return (camera_video_t){.mode = VR_720P60}; }
bool g_sdcard_enable = true, g_sdcard_ready = true;
static bool card_full;
bool sdcard_is_full(void) { return card_full; }
void Display_Osd(bool enable) {}
uint8_t Display_Osd_Readback(void) { return 0; }
void rtc_get_clock(struct rtc_date *rd) { memset(rd, 0, sizeof(*rd)); }
int rtc_has_valid_date(struct rtc_date *rd) { return -1; }
static char clip_a[64], clip_b[64];

static bool is_recording(void) { return dvr_is_recording && rec->recording; }
static bool is_stopped(void) { return !dvr_is_recording && !rec->recording; }
static bool shows_again(void) { return shown("Recording again"); }
static bool shows_restarting(void) { return shown("Starting again"); }
static bool shows_gave_up(void) { return shown("check the SD card"); }
static bool shows_full(void) { return shown("full"); }
static bool shows_nothing(void) { return shown(NULL); }
static bool shows_no_card(void) { return shown("no SD card"); }

static bool may_change_source(void) { return !dvr_defer_transition(NULL, 0); }

static void settle(void) {
    dvr_cmd(DVR_STOP);
    assert(within(3, is_stopped));
    wait_s(2); // Long enough for a wrong retry to show itself.
    assert(is_stopped() && shown(NULL));
}

int main(void) {
    prepare();
    snprintf(clip_a, sizeof(clip_a), "/tmp/hdz-a-%d.ts", (int)getpid());
    snprintf(clip_b, sizeof(clip_b), "/tmp/hdz-b-%d.ts", (int)getpid());
    pid_t pid = start_recorder();
    dvr_init();

    // An unasked stop is repaired and shown.
    dvr_cmd(DVR_START);
    assert(within(3, is_recording) && shown(NULL));
    rec->drop = 1;
    assert(within(3, shows_again) && is_recording());

    // A stop that was asked for stays stopped, also between tries.
    settle();
    rec->refuse = 1;
    dvr_cmd(DVR_START);
    assert(within(3, shows_restarting));
    int starts = rec->starts;
    settle();
    assert(rec->starts <= starts + 1);

    // Tries are limited, and the recorder is told to stop trying too.
    starts = rec->starts;
    int stops = rec->stops;
    dvr_cmd(DVR_START);
    assert(within(20, shows_gave_up));
    wait_s(1);
    assert(rec->starts == starts + 4 && rec->stops == stops + 1);
    // Auto-record asks many times a second; it must wait its turn.
    for (int i = 0; i < 100; i++, wait_s(0.1)) dvr_auto_start();
    assert(rec->starts == starts + 4);
    // A person can try again at once.
    rec->refuse = 0;
    dvr_cmd(DVR_START);
    assert(within(3, is_recording) && shown(NULL));

    // The recorder crashes and is started again: recording carries on.
    end_recorder(pid);
    pid = start_recorder();
    assert(within(6, shows_again) && is_recording());

    // A recorder that resumes by itself is kept, not stopped.
    wait_s(62); // Stable for long enough to earn new tries, all three:
    rec->refuse = 1;
    rec->drop = 1;
    starts = rec->starts;
    assert(within(20, shows_gave_up) && rec->starts == starts + 3);
    rec->refuse = 0;
    dvr_cmd(DVR_START);
    assert(within(3, is_recording) && shown(NULL));
    rec->refuse = 1;
    rec->drop = 1;
    assert(within(3, shows_restarting));
    rec->resume = 1;
    assert(within(3, shows_again) && is_recording());
    rec->refuse = 0;

    // Card full: no retries, and it says so.
    starts = rec->starts;
    card_full = true;
    rec->drop = 1;
    assert(within(3, shows_full));
    wait_s(12);
    assert(rec->starts == starts && is_stopped());
    card_full = false;

    // Card pulled: it says so, and carries on if the card comes back quickly.
    dvr_cmd(DVR_START);
    assert(within(3, is_recording));
    g_sdcard_enable = g_sdcard_ready = false;
    rec->drop = 1;
    assert(within(3, shows_no_card));
    starts = rec->starts;
    wait_s(2);
    assert(rec->starts == starts);
    g_sdcard_enable = g_sdcard_ready = true;
    assert(within(3, shows_again) && is_recording());
    // Not back in time: give up, but auto-record starts as soon as it is back.
    g_sdcard_enable = g_sdcard_ready = false;
    rec->drop = 1;
    assert(within(3, shows_no_card));
    wait_s(31);
    assert(is_stopped() && shows_no_card());
    dvr_auto_start();
    assert(shows_no_card());
    g_sdcard_enable = g_sdcard_ready = true;
    wait_s(1);
    assert(is_stopped() && shown(NULL)); // It does not start by itself any more.
    dvr_auto_start();
    assert(within(3, is_recording));
    settle();

    // Asking a dead recorder to record says why nothing happens.
    end_recorder(pid);
    wait_s(10);
    dvr_cmd(DVR_START);
    assert(shown("does not answer") && !record_pending);
    dvr_auto_start();
    assert(shown("does not answer"));
    pid = start_recorder();
    assert(within(3, shows_nothing) && is_stopped());

    // Changing source cancels a pending restart.
    rec->refuse = 1;
    dvr_cmd(DVR_START);
    assert(within(3, shows_restarting));
    assert(dvr_defer_transition(NULL, 0));
    assert(shown(NULL));
    rec->refuse = 0;
    starts = rec->starts;
    assert(within(12, may_change_source));
    wait_s(12);
    assert(rec->starts == starts && is_stopped());
    dvr_stop_live();
    wait_s(1);

    // Favourites go to the segment being written, timed from its start.
    char path[128];
    uint32_t ms;
    set_file(NOW_RECORDING_FILE, clip_a);
    dvr_cmd(DVR_START);
    assert(within(3, is_recording));
    wait_s(2.5);
    assert(dvr_current_clip(path, sizeof(path), &ms) && !strcmp(path, clip_a) && ms > 1000);
    set_file(NOW_RECORDING_FILE, clip_b);
    dvr_star();
    wait_s(0.3);
    snprintf(path, sizeof(path), "%s%s", clip_a, REC_starSUFFIX);
    assert(access(path, F_OK) != 0);
    snprintf(path, sizeof(path), "%s%s", clip_b, REC_starSUFFIX);
    FILE *star = fopen(path, "r");
    char line[32] = "";
    assert(star && fgets(line, sizeof(line), star) && !strcmp(line, "0:00 star\n"));
    fclose(star);
    unlink(path);
    dvr_cmd(DVR_STOP);
    assert(within(3, is_stopped));
    wait_s(0.1);
    assert(!dvr_current_clip(path, sizeof(path), &ms));

    end_recorder(pid);
    clean_up();
    puts("DVR restart: repaired, limited, shown, cancelled, card and crash cases passed");
    return 0;
}
