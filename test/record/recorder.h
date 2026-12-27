// The real worker of the app, and a stand-in recorder in a process of its own, on
// the real message queue. Time runs faster than on a clock: it moves by what the
// worker sleeps, and that takes only half a millisecond each.
#pragma once
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/msg.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/vfs.h>
#include <sys/wait.h>
#include <time.h>

#define OWN_DVR
#include "../source/app.h"
#include "driver/rtc.h"
#include "../recorder/record_control.h"
#include "record/record_definitions.h"
#include "ui/page_common.h"

static struct {
    volatile int starts, stops, hellos, recording, trace;
    volatile unsigned pid;
    volatile int refuse;     // Refuse START.
    volatile int stop_error; // STOP leaves it recording.
    volatile int drop;       // Stop recording now, unasked.
    volatile int resume;     // Start recording now, unasked.
    volatile int hold;       // Do not answer this command.
    volatile int held;       // It was asked for.
    char config[160];        // The one of the last START.
} *rec;

static void nap(void) { syscall(SYS_nanosleep, &(struct timespec){0, 500000}, NULL); }
static void on_sleep(long us) { nap(), skip_us(us); }
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}
static void wait_s(double seconds) {
    for (double end = now() + seconds; now() < end;) nap();
}

static int statfs_(struct statfs *fs) {
    memset(fs, 0, sizeof(*fs));
    fs->f_type = 0x01021994; // The worker insists on memory for its config.
    return 0;
}
int statfs(const char *path, struct statfs *fs) { return statfs_(fs); }
int statfs64(const char *path, struct statfs64 *fs) { return statfs_((struct statfs *)fs); }
static int run(const char *command) { // goggles.c has a system() that does nothing.
    pid_t pid = fork();
    int status;
    if (!pid) execl("/bin/sh", "sh", "-c", command, NULL), _exit(127);
    return waitpid(pid, &status, 0) == pid ? status : -1;
}

// Like the one that the storage scripts start: it replaces the queue of the last.
static pid_t start_recorder(void) {
    pid_t parent = getpid();
    rec->recording = 0;
    pid_t pid = fork();
    if (pid) return pid;
    int queue = msgget(RECORD_CONTROL_KEY, 0);
    if (queue >= 0) msgctl(queue, IPC_RMID, NULL);
    queue = msgget(RECORD_CONTROL_KEY, IPC_CREAT | IPC_EXCL | 0600);
    if (queue < 0) _exit(1);
    for (record_control_request_t r;; nap()) {
        if (getppid() != parent) _exit(0); // The test ended without us.
        if (rec->drop) rec->recording = rec->drop = 0;
        if (rec->resume) rec->recording = 1, rec->resume = 0;
        if (msgrcv(queue, &r, sizeof(r) - sizeof(long), RECORD_CONTROL_TYPE, IPC_NOWAIT) < 0) continue;
        while (rec->hold == (int)r.command) rec->held = 1, nap();
        int error = 0;
        if (r.command == RECORD_START) {
            memcpy(rec->config, r.config, sizeof(rec->config));
            rec->starts++;
            if (rec->refuse) error = EIO;
            else rec->recording = 1;
        } else if (r.command == RECORD_STOP || r.command == RECORD_PAUSE) {
            if (r.command == RECORD_STOP) rec->stops++;
            if (rec->stop_error) error = rec->stop_error;
            else rec->recording = 0;
        }
        rec->trace = r.trace_enabled;
        record_control_reply_t reply = {.type = (long)r.owner + 1024, .magic = r.magic, .owner = r.owner, .cookie = r.cookie,
            .sequence = r.sequence, .command = r.command, .recorder = getpid(), .error = error, .recording = rec->recording};
        msgsnd(queue, &reply, sizeof(reply) - sizeof(long), IPC_NOWAIT);
        rec->pid = getpid();
        rec->hellos++;
    }
}
static void end_recorder(pid_t pid) {
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
}

static bool within(double seconds, bool (*check)(void)) {
    for (double end = now() + seconds; now() < end; nap())
        if (check()) return true;
    return false;
}
static bool shown(const char *text) {
    const char *status = dvr_transition_status();
    return text ? status && strstr(status, text) : !status;
}

static void prepare(void) {
    rec = mmap(NULL, sizeof(*rec), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    assert(rec != MAP_FAILED);
    alarm(120);
    tracing = false;
    g_setting = g_setting_defaults;
    set_file(REC_CONF, "[record]\ntype=mp4\n");
    freeze_time();
    sleeping = on_sleep;
}
static void clean_up(void) {
    msgctl(msgget(RECORD_CONTROL_KEY, 0), IPC_RMID, NULL);
    char command[64];
    snprintf(command, sizeof(command), "rm -r /tmp/hdz-dvr-control/%d", (int)getpid());
    assert(run(command) == 0);
}
