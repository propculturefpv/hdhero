// What the Firmware page believes about an update must match what happened.
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "util/update_monitor.h"

static char dir[] = "/tmp/hdz-monitor-XXXXXX";

static void put(const char *name, const char *text) {
    char path[256];
    snprintf(path, sizeof(path), "%s/%s", dir, name);
    FILE *f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

static void test_results(void) {
    assert(update_monitor_run("echo working; echo 'all done'") == UPDATE_DONE);
    assert(update_monitor_run("echo skip") == UPDATE_NOT_FOUND);
    assert(update_monitor_run("echo repeat") == UPDATE_AMBIGUOUS);
    assert(update_monitor_run("echo 'nothing was changed'; exit 1") == UPDATE_FAILED);
    assert(update_monitor_run("echo 'update incomplete'; exit 2") == UPDATE_INCOMPLETE);
    // Claims of success do not count without a clean exit.
    assert(update_monitor_run("echo 'all done'; exit 1") == UPDATE_FAILED);
    assert(update_monitor_run("echo 'all done'; exit 2") == UPDATE_INCOMPLETE);
    // Dying part way tells us nothing about the flash, so assume the worst.
    assert(update_monitor_run("echo 'all done'; kill -9 $$") == UPDATE_INCOMPLETE);
    assert(update_monitor_run("exit 0") == UPDATE_FAILED);
    assert(update_monitor_run("/nonexistent/update.sh 2>/dev/null") == UPDATE_FAILED);
    // Trailing blank lines and carriage returns are not a different answer.
    assert(update_monitor_run("printf 'all done\\r\\n\\n'") == UPDATE_DONE);
}

static void test_words_in_output_are_not_results(void) {
    // A file name holding "skip" used to end the read, and the closed pipe
    // then killed the script in the middle of writing flash.
    char command[512], path[256];
    snprintf(path, sizeof(path), "%s/finished", dir);
    snprintf(command, sizeof(command),
             "echo 'Flashing HDZERO_GOGGLE2-skip-repeat-all done.bin'; "
             "for i in 1 2 3; do sleep 0.1; echo step $i; done; touch %s; echo 'all done'",
             path);
    assert(update_monitor_run(command) == UPDATE_DONE);
    assert(access(path, F_OK) == 0);
    assert(update_monitor_run("echo 'all done with step 1'; echo 'then it broke'; exit 2") == UPDATE_INCOMPLETE);
}

static void test_waits_for_the_end(void) {
    // "all done" is not the end while the script is still running.
    char command[512], path[256];
    snprintf(path, sizeof(path), "%s/late", dir);
    snprintf(command, sizeof(command), "echo 'all done'; sleep 0.3; touch %s", path);
    assert(update_monitor_run(command) == UPDATE_DONE);
    assert(access(path, F_OK) == 0);
}

static void test_long_lines(void) {
    assert(update_monitor_run("head -c 5000 /dev/zero | tr '\\0' x; echo; echo 'all done'") == UPDATE_DONE);
    // The tail of a long line must not pass for a line of its own.
    assert(update_monitor_run("i=0; while [ $i -lt 300 ]; do printf 'all done'; i=$((i+1)); done; echo") == UPDATE_FAILED);
}

static void test_progress(void) {
    update_progress_t p = {9, 9, 9};
    update_progress_read(dir, &p);
    assert(p.vtx == 0 && p.goggle == 0 && p.seconds == 0);
    put("progress_goggle", "45\n");
    put("progress_goggle_secs", "77\n");
    put("progress_vtx", "12\n");
    update_progress_read(dir, &p);
    assert(p.vtx == 12 && p.goggle == 45 && p.seconds == 77);
    // The script truncates the file before it writes the next value.
    put("progress_goggle", "");
    put("progress_goggle_secs", "junk");
    update_progress_read(dir, &p);
    assert(p.goggle == 0 && p.seconds == 0);
}

static void test_quoting(void) {
    char command[256] = "printf %s";
    assert(update_command_append(command, sizeof(command), "a b'c $(x) (1).bin") == 0);
    FILE *f = popen(command, "r");
    char out[64] = "";
    assert(f && fgets(out, sizeof(out), f) && pclose(f) == 0);
    assert(strcmp(out, "a b'c $(x) (1).bin") == 0);

    char small[16] = "rm";
    assert(update_command_append(small, sizeof(small), "/much/too/long/for/this") == -1);
    assert(small[0] == '\0');
}

static void test_incomplete_until_done(void) {
    assert(update_still_incomplete(false, UPDATE_INCOMPLETE));
    // A second try that is refused leaves the goggles half updated.
    assert(update_still_incomplete(true, UPDATE_FAILED));
    assert(update_still_incomplete(true, UPDATE_NOT_FOUND));
    assert(update_still_incomplete(true, UPDATE_AMBIGUOUS));
    assert(!update_still_incomplete(true, UPDATE_DONE));
    assert(!update_still_incomplete(false, UPDATE_FAILED));
}

int main(void) {
    assert(mkdtemp(dir));
    test_results();
    test_words_in_output_are_not_results();
    test_waits_for_the_end();
    test_long_lines();
    test_progress();
    test_quoting();
    test_incomplete_until_done();
    puts("update monitor: all checks passed");
    return 0;
}
