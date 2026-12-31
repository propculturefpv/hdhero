// Recording from the side of the app: a recorder on a made up message queue, that
// is late, refuses, dies and comes back, and a clock that only moves while the
// worker sleeps. Everything asked of the recorder is printed, and what the pilot
// sees. expected/ was recorded from dvr.c.
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <semaphore.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/msg.h>
#include <sys/stat.h>
#include <sys/vfs.h>
#include <sys/wait.h>

#define OWN_DVR
#include "../source/app.h"
#include "../recorder/record_control.h"
#include "driver/i2c.h"
#include "driver/rtc.h"
#include "record/record_definitions.h"
#include "ui/page_common.h"


app_state_t g_app_state = APP_STATE_VIDEO;
bool g_sdcard_enable = true, g_sdcard_ready = true;
static bool card_full, no_tmpfs;
static video_resolution_t camera = VR_720P60;
static struct rtc_date date = {.year = 2026, .month = 10, .day = 7, .hour = 12, .min = 30};
static int date_error;
bool sdcard_is_full(void) { return card_full; }
camera_video_t camera_video_snapshot(void) { return (camera_video_t){.mode = camera}; }
void Display_Osd(bool on) { printf("osd %d\n", on); }
uint8_t Display_Osd_Readback(void) { return 0; }
void rtc_get_clock(struct rtc_date *rd) { *rd = date; }
int rtc_has_valid_date(struct rtc_date *rd) { return date_error; }
int system(const char *command) { return printf("$ %s\n", command), 0; }
static int statfs_(struct statfs *fs) {
    memset(fs, 0, sizeof(*fs));
    fs->f_type = no_tmpfs ? 1 : 0x01021994;
    return 0;
}
int statfs(const char *path, struct statfs *fs) { return statfs_(fs); }
int statfs64(const char *path, struct statfs64 *fs) { return statfs_((struct statfs *)fs); }

// The clock. The worker runs while it is before `until`, in milliseconds.
static long now, until;
static sem_t go, stopped, write_trace;
static void on_sleep(long us) {
    static __thread bool other;
    static bool known;
    if (!known) known = other = true; // The writer of the trace sleeps first.
    if (other) {
        sem_wait(&write_trace);
        return;
    }
    now += us / 1000;
    skip_us(us);
    if (now >= until) {
        sem_post(&stopped);
        sem_wait(&go);
    }
}
static void let(long ms) {
    until = now + ms;
    sem_post(&go);
    sem_wait(&stopped);
}

// The recorder.
static struct {
    int queue; // 0: there is none
    unsigned pid;
    bool alive, recording, full, denied;
    int error, stop_error, delay; // delay -1: never answers
    bool stuck;                   // STOP leaves it recording
} recorder;
static record_control_reply_t reply;
static long reply_at = -1;
static const char *const names[] = {"?", "hello", "START", "STOP", "live stop", "config", "pause"};

static void show_config(const char *path, bool all) {
    char line[200];
    FILE *f = fopen(path, "r");
    if (!f) puts("  no config");
    while (all && f && fgets(line, sizeof(line), f)) printf("  %s", line);
    if (f) fclose(f);
    char folder[80];
    snprintf(folder, sizeof(folder), "/tmp/hdz-dvr-control/%d", (int)getpid());
    struct dirent **files;
    int count = scandir(folder, &files, NULL, alphasort);
    for (int i = 0; i < count; i++) printf(" %s", files[i]->d_name);
    puts(count < 0 ? " no folder" : "");
}

int msgget(key_t key, int flags) {
    if (key != RECORD_CONTROL_KEY || flags) printf("queue %x flags %x\n", key, flags);
    errno = ENOENT;
    return recorder.queue ? recorder.queue : -1;
}
int msgctl(int queue, int command, struct msqid_ds *info) {
    if (command != IPC_STAT) printf("msgctl %d\n", command);
    memset(info, 0, sizeof(*info));
    info->msg_perm.uid = geteuid();
    info->msg_perm.mode = recorder.denied ? 0666 : 0600;
    return 0;
}
int msgsnd(int queue, const void *message, size_t size, int flags) {
    const record_control_request_t *r = message;
    if (queue != recorder.queue) return errno = EINVAL, -1;
    if (recorder.full) return errno = EAGAIN, -1;
    if (r->type != RECORD_CONTROL_TYPE || r->magic != RECORD_CONTROL_MAGIC || r->owner != (unsigned)getpid() || !r->cookie ||
        size != sizeof(*r) - sizeof(long) || flags != IPC_NOWAIT) puts("bad request");
    static unsigned sequence;
    if (r->sequence <= sequence) puts("bad sequence");
    sequence = r->sequence;
    if (r->command != RECORD_HELLO) {
        const char *name = strrchr(r->config, '/');
        printf("%ld: %s trace %d %s\n", now, names[r->command], r->trace_enabled, name ? name + 1 : r->config);
        show_config(r->config, r->command == RECORD_START);
    }
    int error = 0;
    switch (r->command) {
    case RECORD_START:
        error = recorder.error;
        if (!error) recorder.recording = true;
        break;
    case RECORD_STOP: case RECORD_PAUSE:
        error = recorder.stop_error;
        if (!recorder.stuck) recorder.recording = false;
        break;
    case RECORD_LIVE_STOP: case RECORD_CONFIG: error = recorder.error; break;
    }
    reply = (record_control_reply_t){.type = r->owner + 1024, .magic = r->magic, .owner = r->owner, .cookie = r->cookie,
        .sequence = r->sequence, .command = r->command, .recorder = recorder.pid, .error = error, .recording = recorder.recording};
    reply_at = recorder.alive && recorder.delay >= 0 ? now + recorder.delay : -1;
    return 0;
}
ssize_t msgrcv(int queue, void *message, size_t size, long type, int flags) {
    if (queue != recorder.queue) return errno = EIDRM, -1;
    if (reply_at < 0 || now < reply_at || type != reply.type) return errno = ENOMSG, -1;
    if (now % 7 == 0 && reply_at != now) { // An answer to someone else comes first.
        record_control_reply_t old = reply;
        old.sequence--;
        memcpy(message, &old, sizeof(old));
        return size;
    }
    memcpy(message, &reply, sizeof(reply));
    reply_at = -1;
    return size;
}
int kill(pid_t pid, int signal) {
    if (recorder.alive && (unsigned)pid == recorder.pid) return 0;
    return errno = ESRCH, -1;
}

static void start_recorder(void) {
    static int count;
    count++;
    memset(&recorder, 0, sizeof(recorder));
    recorder.queue = 100 + count;
    recorder.pid = 5000 + count;
    recorder.alive = true;
    reply_at = -1;
}
static void end_recorder(void) {
    recorder.alive = false;
    reply_at = -1;
}

#if defined(HDZGOGGLE2)
enum { TARGET = 2 };
#elif defined(HDZBOXPRO)
enum { TARGET = 3 };
#else
enum { TARGET = 1 };
#endif
static int resumed;
static void resume(uintptr_t argument) {
    printf("go on %d, defer %d\n", (int)argument, dvr_defer_transition(NULL, 0));
    resumed++;
}

static void show(void) {
    char path[256];
    uint32_t ms = 0;
    const char *status = dvr_transition_status();
    bool active = dvr_current_clip(path, sizeof(path), &ms);
    printf("= %ld recording %d pending %d blocked %d live %d clip %s %u: %s\n", now, dvr_is_recording, record_pending,
           dvr_input_blocked(), dvr_live_audio_is_enabled(), active ? path : "none", active ? ms : 0, status ? status : "");
}
static void story_(const char *text) { printf("\n== %s\n", text); }
static void step(long ms) { let(ms), show(); }

static void fail_writes(bool fail) { // Something else is where the new config goes.
    char path[100];
    snprintf(path, sizeof(path), "/tmp/hdz-dvr-control/%d/pending.conf", (int)getpid());
    fail ? mkdir(path, 0700) : rmdir(path);
}
static void show_star(const char *path) {
    char name[100], line[100];
    snprintf(name, sizeof(name), "%s" REC_starSUFFIX, path);
    FILE *f = fopen(name, "r");
    printf("star %s:", path);
    while (f && fgets(line, sizeof(line), f)) printf(" %.*s", (int)strcspn(line, "\n"), line);
    putchar('\n');
    if (f) fclose(f);
    unlink(name);
}

static void quiet(void) { // Stop and let all timers run out.
    dvr_cmd(DVR_STOP);
    step(100);
    step(70000);
}

static void formats(void) {
    story_("sources and settings");
    for (int i = 0; i < 160; i++) {
        g_source_info.source = i % 4;
        camera = i % (VR_1080P24 + 1);
        g_hw_stat.is_av_in = next(2);
        g_hw_stat.av_pal[0] = next(2), g_hw_stat.av_pal[1] = next(2);
        g_hw_stat.hdmiin_vtmg = next(7);
        g_setting.record.format_ts = next(2);
        g_setting.record.bitrate_scale = next(6);
        g_setting.record.rc_mode = next(2);
        g_setting.record.vbr_quality = next(10);
        g_setting.record.vbr_max_qp = 30 + next(20);
        g_setting.record.audio = next(2);
        g_setting.record.audio_source = next(5);
        g_setting.record.mic_gain = next(12), g_setting.record.linein_gain = next(12);
        g_setting.record.naming = next(3);
        g_setting.record.rolling = next(2);
        g_setting.record.osd = next(2);
        date.year = next(4) ? 2026 : 1970;
        date_error = next(5) ? 0 : -1;
        if (next(2)) {
            static const char *const labels[] = {"Heat 3 / Round 2", "a--b  c", "  x", "", "abcdefghijklmnopqrstuvwxyz0123456789 abcdefghijklmnopqrstuvwxyz", "\xc3\xa4_1."};
            const char *label = labels[next(6)];
            dvr_set_race_label((const uint8_t *)label, strlen(label));
        }
        if (next(8) == 0) dvr_clear_race_label();
        if (next(6) == 0) step(299000);
        if (next(6) == 0) step(2000);
        dvr_update_vi_conf(next(VR_1080P60 + 1));
        dvr_cmd(DVR_START);
        step(100);
        dvr_cmd(DVR_STOP);
        step(100);
    }
    g_source_info.source = SOURCE_HDZERO;
    g_setting.record.rolling = false;
    date.year = 2026, date_error = 0;
}

static void restarts(void) {
    story_("an unasked stop is repaired");
    dvr_cmd(DVR_START), step(300);
    recorder.recording = false;
    for (int i = 0; i < 8; i++) step(500);
    step(10000);
    story_("a stop between tries stays");
    recorder.recording = false, recorder.error = EIO;
    step(2500);
    quiet();
    story_("tries are limited");
    dvr_cmd(DVR_START);
    for (int i = 0; i < 40; i++) dvr_auto_start(), step(500);
    recorder.error = 0;
    dvr_cmd(DVR_START), step(500);
    story_("the recorder crashes and comes back");
    end_recorder(), step(700), start_recorder();
    for (int i = 0; i < 8; i++) step(500);
    story_("it goes on by itself after a while");
    step(61000);
    recorder.error = EIO, recorder.recording = false, step(1500);
    recorder.recording = true, step(1500);
    recorder.error = 0;
    story_("full card");
    card_full = true, recorder.recording = false, step(1500);
    step(40000);
    dvr_cmd(DVR_START), step(1000);
    card_full = false;
    quiet();
    story_("card pulled and back in time");
    dvr_cmd(DVR_START), step(500);
    g_sdcard_enable = g_sdcard_ready = false, recorder.recording = false, step(5000);
    g_sdcard_enable = true, step(1000);
    g_sdcard_ready = true, step(5000);
    story_("not in time");
    g_sdcard_enable = g_sdcard_ready = false, recorder.recording = false, step(20000), step(20000);
    dvr_auto_start(), step(500);
    g_sdcard_enable = g_sdcard_ready = true, step(500);
    dvr_auto_start(), step(500);
    quiet();
    story_("asking a dead recorder");
    end_recorder(), step(20000);
    dvr_cmd(DVR_START), step(500);
    dvr_auto_start(), dvr_toggle(), step(500);
    start_recorder(), step(1000);
    story_("a new source cancels a restart");
    recorder.error = EIO, dvr_cmd(DVR_START), step(500);
    printf("defer %d\n", dvr_defer_transition(NULL, 0)), show();
    recorder.error = 0, step(500);
    printf("defer %d\n", dvr_defer_transition(NULL, 0));
    dvr_stop_live(), step(500);
    recorder.error = 0;
}

static void transitions(void) {
    static const int delays[] = {0, 50, 3000, 16000, 40000, -1};
    for (int i = 0; i < 24; i++) {
        story_("switch");
        g_app_state = i % 5 ? APP_STATE_VIDEO : APP_STATE_SLEEP;
        if (i & 1) dvr_cmd(DVR_START);
        step(300);
        recorder.delay = delays[i / 2 % 6];
        if (i >= 12) recorder.stuck = i % 4 == 1, recorder.stop_error = i % 3 ? 0 : ENOSPC;
        printf("defer %d\n", dvr_defer_transition(resume, i));
        printf("defer %d\n", dvr_defer_transition(resume, 99)); // The first one counts.
        dvr_cmd(DVR_START);
        for (int j = 0; j < 90 && resumed <= i; j++) dvr_poll(), let(500), j % 5 ? (void)0 : show();
        show();
        printf("went on: %d\n", resumed == i + 1);
        resumed = i + 1;
        start_recorder(), step(12000);
        while (dvr_input_blocked()) dvr_poll(), step(500);
        resumed = i + 1;
        quiet();
    }
    g_app_state = APP_STATE_VIDEO;
}

static void stars(void) {
    char a[64], b[64], more[80];
    snprintf(a, sizeof(a), "/tmp/hdz-a-%d.ts", TARGET);
    snprintf(b, sizeof(b), "/tmp/hdz-b-%d.ts", TARGET);
    snprintf(more, sizeof(more), "%s\r\nmore", b);
    story_("stars");
    set_file(NOW_RECORDING_FILE, a);
    dvr_star(), step(100);
    show_star(a);
    dvr_cmd(DVR_START), step(83000), show_star(a);
    dvr_star(), step(100);
    dvr_star(), step(1500);
    set_file(NOW_RECORDING_FILE, more);
    dvr_star(), step(300);
    set_file(NOW_RECORDING_FILE, "\n"), step(1500);
    dvr_star(), step(300);
    show_star(a), show_star(b);
    dvr_cmd(DVR_STOP), step(200);
    dvr_star(), step(200);
    show_star(a), show_star(b);
    set_file(NOW_RECORDING_FILE, NULL);
}

static void show_trace(void) {
    char line[700];
    FILE *f = fopen("/mnt/extsd/dvr_dbg.log", "r");
    while (f && fgets(line, sizeof(line), f)) {
        char *retries = strstr(line, " retries=0"); // Only the C version tried again.
        if (retries) strcpy(retries, "\n");
        printf("trace %s", line + 20); // Without the time.
    }
    if (f) fclose(f);
    unlink("root/card_dvr_dbg.log");
}

static void files(void) {
    story_("the config cannot be written");
    fail_writes(true), dvr_cmd(DVR_START), step(3000);
    dvr_update_vi_conf(VR_1080P30), step(3000);
    fail_writes(false), step(3000);
    quiet();
    story_("the queue is full, or belongs to someone else");
    recorder.full = true, dvr_cmd(DVR_START), step(2000), dvr_cmd(DVR_STOP), step(9000);
    recorder.full = false, step(3000);
    end_recorder(), step(3000), start_recorder(), recorder.denied = true, step(8000);
    recorder.denied = false, step(3000);
    quiet();
    story_("logging");
    dvr_trace_set_enabled(true), step(300);
    dvr_cmd(DVR_START), step(300);
    end_recorder(), step(9000), start_recorder(), step(9000);
    sem_post(&write_trace);
    pause_ms(300);
    show_trace();
    dvr_trace_set_enabled(false), step(300);
    quiet();
}

static void audio(void) {
    story_("audio");
    for (int i = -2; i < 13; i++) {
        dvr_set_dvr_audio_volume(i), dvr_set_live_audio_volume(i), dvr_set_mic_gain(i), dvr_set_linein_gain(i);
        dvr_select_audio_source(i);
    }
    for (int i = 0; i < 60; i++) {
        g_setting.record.live_audio_volume = next(12);
        switch (next(3)) {
        case 0: dvr_enable_line_out(next(2)); break;
        case 1: dvr_mute_live_audio(); break;
        default: dvr_restore_live_audio();
        }
        show();
    }
}

static void anything(void) {
    story_("anything");
    for (int i = 0; i < 6000; i++) {
        int what = next(26);
        printf("- %d\n", what);
        switch (what) {
        case 0: case 1: case 2: dvr_cmd(DVR_START); break;
        case 3: dvr_cmd(DVR_STOP); break;
        case 4: dvr_toggle(); break;
        case 5: case 6: dvr_auto_start(); break;
        case 7: dvr_stop_live(); break;
        case 8: dvr_update_vi_conf(next(VR_1080P60 + 1)); break;
        case 9: printf("defer %d\n", dvr_defer_transition(next(3) ? resume : NULL, i)); break;
        case 10: recorder.error = next(3) ? 0 : EIO; break;
        case 11: recorder.stop_error = next(4) ? 0 : EIO, recorder.stuck = next(5) == 0; break;
        case 12: recorder.delay = next(6) ? (int)next(3) * 40 : (int)next(3) * 17000 - 1; break;
        case 13: if (next(3) == 0) end_recorder(); break;
        case 14: case 15: if (!recorder.alive || next(6) == 0) start_recorder(); break;
        case 16: recorder.recording = false; break;
        case 17: if (next(4) == 0) recorder.recording = true; break;
        case 18: g_sdcard_enable = next(4) != 0, g_sdcard_ready = g_sdcard_enable && next(4); break;
        case 19: card_full = next(4) == 0, g_setting.record.rolling = next(4) == 0; break;
        case 20: g_app_state = next(6) ? APP_STATE_VIDEO : APP_STATE_SLEEP; break;
        case 21: recorder.full = next(4) == 0; break;
        case 22: fail_writes(next(8) == 0); break;
        case 23: step(next(20000)); break;
        default: dvr_poll();
        }
        if (next(3)) dvr_poll();
        step(next(4) ? next(300) : next(4000));
    }
}

static int on_register(int port, int device, int reg) {
    printf("read %d:%x %x\n", port, device, reg);
    return 7;
}

static void on_log(const char *text) {
    if (strncmp(text, "System Execute", 14)) printf("log %s\n", text);
}

// Whether an app ran before in this boot: its folder is still there.
static bool ran_before = true;
int access(const char *path, int mode) {
    if (strcmp(path, "/tmp/hdz-dvr-control")) printf("access %s\n", path);
    return ran_before ? 0 : (errno = ENOENT, -1);
}

static void begin(void) {
    dvr_trace_init();
    pause_ms(100);
    dvr_init();
    dvr_init();
    sem_wait(&stopped);
}

// The first source opens before a recorder answers. After a restart of the app
// alone, the recorder may still be recording.
static void first_source(bool again) {
    fflush(stdout);
    if (fork() == 0) {
        ran_before = again;
        story_(again ? "the app starts again" : "the goggles start");
        begin();
        printf("defer %d\n", dvr_defer_transition(resume, 1)), step(200);
        dvr_cmd(DVR_START), step(200);
        printf("defer %d\n", dvr_defer_transition(resume, 2)), step(200);
        start_recorder(), step(1000), dvr_poll(), step(200);
        dvr_cmd(DVR_START), step(300);
        printf("defer %d\n", dvr_defer_transition(resume, 3)), step(300), dvr_poll(), show();
        fflush(stdout);
        _exit(0);
    }
    wait(NULL);
}

int main(void) {
    tracing = false;
    setvbuf(stdout, NULL, _IOFBF, 1 << 20);
    if (fork() == 0) { // It needs a folder in memory for its config.
        no_tmpfs = true;
        g_setting = g_setting_defaults;
        start_recorder();
        dvr_init();
        pause_ms(400);
        dvr_cmd(DVR_START);
        printf("no tmpfs: defer %d\n", dvr_defer_transition(resume, 1));
        show();
        fflush(stdout);
        _exit(0);
    }
    wait(NULL);
    char place[] = "/tmp/hdz-control-XXXXXX";
    if (!mkdtemp(place) || chdir(place)) abort(); // The trace goes here.
    clear_files();
    freeze_time();
    logged = on_log;
    sem_init(&go, 0, 0), sem_init(&stopped, 0, 0), sem_init(&write_trace, 0, 0);
    sleeping = on_sleep;
    registers = on_register;
    iic_init();
    g_setting = g_setting_defaults;
    set_file(REC_CONF, "[record]\ntype=mp4\n[old]\nkey=1\n");
    set_file(NOW_RECORDING_FILE, NULL);
    first_source(false);
    first_source(true);
    start_recorder();
    begin();
    step(1000);
    formats();
    restarts();
    transitions();
    stars();
    files();
    audio();
    anything();
    char folder[120];
    snprintf(folder, sizeof(folder), "rm -r /tmp/hdz-dvr-control/%d %s", (int)getpid(), place);
    FILE *remove = popen(folder, "r");
    pclose(remove);
    fflush(stdout);
    _exit(0);
}
