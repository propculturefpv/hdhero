// Recording that ends without being asked: started again, with limits, and shown.
// Runs the real control worker against a stand-in recorder on the real queue.
#include <assert.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/msg.h>
#include <sys/wait.h>
#include <unistd.h>

#include "driver/rtc.h"

#define DVR_RECORDER_GRACE_S 1
#define DVR_RETRY_DELAYS {0, 1, 1}
#define DVR_RETRY_STABLE_S 3
#define DVR_RETRY_WAIT_S 3
#define DVR_RETRY_REST_S 3
#if defined(__linux__)
#include <sys/vfs.h>
#define statfs(path, fs) ((fs)->f_type = 0x01021994, 0)
#endif
#include "record/record_definitions.h"
#undef NOW_RECORDING_FILE
static char now_recording[64], clip_a[64], clip_b[64];
#define NOW_RECORDING_FILE now_recording
#include "../../src/core/dvr.c"

setting_t g_setting;
app_state_t g_app_state = APP_STATE_VIDEO;
hw_status_t g_hw_stat;
source_info_t g_source_info;
camera_video_t camera_video_snapshot(void) { return (camera_video_t){.mode = VR_720P60}; }
bool g_sdcard_enable = true, g_sdcard_ready = true;
static bool card_full;
bool sdcard_is_full(void) { return card_full; }
void Display_Osd(bool enable) {}
uint8_t Display_Osd_Readback(void) { return 0; }
void rtc_get_clock(struct rtc_date *rd) { memset(rd, 0, sizeof(*rd)); }
int rtc_has_valid_date(struct rtc_date *rd) { return -1; }
int ini_putl(const char *s, const char *k, long v, const char *f) { return 1; }
static char type[8];
int ini_puts(const char *s, const char *k, const char *v, const char *f) {
    if (!strcmp(k, "type")) snprintf(type, sizeof(type), "%s", v);
    return 1;
}
int ini_gets(const char *s, const char *k, const char *d, char *b, int n, const char *f) { return snprintf(b, n, "%s", type); }
int system_exec(const char *command) { return 0; }
int log_printf(const char *file, const char *func, int line, const int level, const char *fmt, ...) { return 0; }

static struct {
    volatile int starts, stops, recording;
    volatile int refuse; // Refuse START.
    volatile int drop;   // Stop recording now, unasked.
    volatile int resume; // Start recording now, unasked.
} *rec;

static pid_t start_recorder(void) {
    rec->recording = 0;
    pid_t pid = fork();
    if (pid) return pid;
    int queue = record_control_open(true);
    if (queue < 0) _exit(1);
    for (record_control_request_t request;;) {
        if (getppid() == 1) _exit(0); // The test ended without us.
        if (rec->drop) rec->recording = rec->drop = 0;
        if (rec->resume) rec->recording = 1, rec->resume = 0;
        if (record_control_receive(queue, &request) == 1) {
            int error = 0;
            if (request.command == RECORD_START) {
                rec->starts++;
                if (rec->refuse) error = EIO;
                else rec->recording = 1;
            } else if (request.command == RECORD_STOP || request.command == RECORD_PAUSE) {
                if (request.command == RECORD_STOP) rec->stops++;
                rec->recording = 0;
            }
            record_control_reply(queue, &request, error, rec->recording);
        }
        usleep(1000);
    }
}

static void end_recorder(pid_t pid) {
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
}

static bool within(double seconds, bool (*check)(void)) {
    for (int i = 0; i < seconds * 100; i++, usleep(10000))
        if (check()) return true;
    return false;
}
static bool is_recording(void) { return dvr_is_recording && rec->recording; }
static bool is_stopped(void) { return !dvr_is_recording && !rec->recording; }
static bool shown(const char *text) {
    const char *status = dvr_transition_status();
    return text ? status && strstr(status, text) : !status;
}
static bool shows_again(void) { return shown("Recording again"); }
static bool shows_restarting(void) { return shown("Starting again"); }
static bool shows_gave_up(void) { return shown("check the SD card"); }
static bool shows_full(void) { return shown("full"); }
static bool shows_no_card(void) { return shown("no SD card"); }

static void settle(void) {
    dvr_cmd(DVR_STOP);
    assert(within(3, is_stopped));
    usleep(1200000); // Long enough for a wrong retry to show itself.
    assert(is_stopped() && shown(NULL));
}

static void write_text(const char *path, const char *text) {
    FILE *file = fopen(path, "w");
    assert(file && fputs(text, file) >= 0 && fclose(file) == 0);
}

int main(void) {
    rec = mmap(NULL, sizeof(*rec), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    assert(rec != MAP_FAILED);
    snprintf(now_recording, sizeof(now_recording), "/tmp/hdz-now-%d", (int)getpid());
    snprintf(clip_a, sizeof(clip_a), "/tmp/hdz-a-%d.ts", (int)getpid());
    snprintf(clip_b, sizeof(clip_b), "/tmp/hdz-b-%d.ts", (int)getpid());
    config_file = "test_dvr_restart.c";
    pid_t pid = start_recorder();
    dvr_init();
    while (recorder_pid != (unsigned)pid) usleep(10000);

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
    assert(within(6, shows_gave_up));
    usleep(900000);
    assert(rec->starts == starts + 4 && rec->stops == stops + 1);
    // Auto-record asks many times a second; it must wait its turn.
    for (int i = 0; i < 100; i++, usleep(10000)) dvr_auto_start();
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
    sleep(4); // Stable for long enough to earn new tries.
    assert(retry.tries > 0);
    rec->refuse = 1;
    rec->drop = 1;
    assert(within(3, shows_restarting));
    assert(retry.tries <= 2);
    rec->resume = 1;
    assert(within(3, shows_again) && is_recording());
    rec->refuse = 0;

    // Card full: no retries, and it says so.
    starts = rec->starts;
    card_full = true;
    rec->drop = 1;
    assert(within(3, shows_full));
    sleep(1);
    assert(rec->starts == starts && is_stopped());
    card_full = false;

    // Card pulled: it says so, and carries on if the card comes back quickly.
    dvr_cmd(DVR_START);
    assert(within(3, is_recording));
    g_sdcard_enable = g_sdcard_ready = false;
    rec->drop = 1;
    assert(within(3, shows_no_card));
    starts = rec->starts;
    sleep(1);
    assert(rec->starts == starts);
    g_sdcard_enable = g_sdcard_ready = true;
    assert(within(3, shows_again) && is_recording());
    // Not back in time: give up, but auto-record starts as soon as it is back.
    g_sdcard_enable = g_sdcard_ready = false;
    rec->drop = 1;
    assert(within(3, shows_no_card));
    sleep(4);
    assert(!retry.pending && is_stopped() && shows_no_card());
    dvr_auto_start();
    assert(shows_no_card());
    g_sdcard_enable = g_sdcard_ready = true;
    sleep(1);
    assert(is_stopped() && shown(NULL));
    dvr_auto_start();
    assert(within(3, is_recording));
    settle();

    // Asking a dead recorder to record says why nothing happens.
    recorder_set_unavailable(true, "test");
    dvr_cmd(DVR_START);
    assert(shown("does not answer") && !control.desired);
    dvr_auto_start();
    assert(shown("does not answer"));
    recorder_set_unavailable(false, "test");
    assert(shown(NULL));

    // Changing source cancels a pending restart.
    rec->refuse = 1;
    dvr_cmd(DVR_START);
    assert(within(3, shows_restarting));
    assert(dvr_defer_transition(NULL, 0));
    assert(!retry.pending && shown(NULL));
    rec->refuse = 0;
    for (int i = 0; i < 300 && dvr_defer_transition(NULL, 0); i++) usleep(10000);
    dvr_stop_live();
    usleep(500000);

    // Favourites go to the segment being written, timed from its start.
    char path[128];
    uint32_t ms;
    write_text(now_recording, clip_a);
    dvr_cmd(DVR_START);
    assert(within(3, is_recording));
    usleep(1500000);
    assert(dvr_current_clip(path, sizeof(path), &ms) && !strcmp(path, clip_a) && ms > 1000);
    write_text(now_recording, clip_b);
    dvr_star();
    usleep(300000);
    snprintf(path, sizeof(path), "%s%s", clip_a, REC_starSUFFIX);
    assert(access(path, F_OK) != 0);
    snprintf(path, sizeof(path), "%s%s", clip_b, REC_starSUFFIX);
    FILE *star = fopen(path, "r");
    char line[32] = "";
    assert(star && fgets(line, sizeof(line), star) && !strcmp(line, "0:00 star\n"));
    fclose(star);
    unlink(path);
    unlink(now_recording);
    dvr_cmd(DVR_STOP);
    assert(within(3, is_stopped));
    usleep(100000);
    assert(!dvr_current_clip(path, sizeof(path), &ms));

    end_recorder(pid);
    msgctl(msgget(RECORD_CONTROL_KEY, 0), IPC_RMID, NULL);
    snprintf(path, sizeof(path), "rm -rf /tmp/hdz-dvr-control/%d", (int)getpid());
    assert(system(path) == 0);
    puts("DVR restart: repaired, limited, shown, cancelled, card and crash cases passed");
    return 0;
}
