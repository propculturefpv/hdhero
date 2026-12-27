#include "util/update_monitor.h"

#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <sys/types.h>
#if !defined(_WIN32)
#include <sys/wait.h>
#endif

#include <log/log.h>

bool update_still_incomplete(bool before, update_result_t result) {
    return result == UPDATE_INCOMPLETE || (before && result != UPDATE_DONE);
}

update_result_t update_monitor_run(const char *command) {
    char line[128];
    char last[sizeof(line)] = "";
    bool continued = false;

    FILE *stream = popen(command, "r");
    if (!stream)
        return UPDATE_FAILED;

    LOGI("---%s---", command);
    // Read to the very end. Closing the pipe early kills the script on its next
    // line of output, which could be in the middle of writing flash.
    while (fgets(line, sizeof(line), stream)) {
        const size_t length = strcspn(line, "\r\n");
        const bool ended = line[length] != '\0';
        line[length] = '\0';
        if (length > 0) {
            LOGI("%s", line);
            // Only a whole line counts, never a piece of a longer one.
            snprintf(last, sizeof(last), "%s", continued || !ended ? "" : line);
        }
        continued = !ended;
    }

    const int status = pclose(stream);
#if !defined(_WIN32)
    if (status == -1 || !WIFEXITED(status)) {
        LOGE("update script did not exit normally (%d)", status);
        return UPDATE_INCOMPLETE;
    }
    const int code = WEXITSTATUS(status);
#else
    const int code = status;
#endif
    LOGI("update script exited with %d", code);
    if (code == 2)
        return UPDATE_INCOMPLETE;
    if (code != 0)
        return UPDATE_FAILED;
    if (strcmp(last, "all done") == 0)
        return UPDATE_DONE;
    if (strcmp(last, "skip") == 0)
        return UPDATE_NOT_FOUND;
    if (strcmp(last, "repeat") == 0)
        return UPDATE_AMBIGUOUS;
    return UPDATE_FAILED;
}

static int read_number(const char *dir, const char *name) {
    char path[256];
    int value = 0;

    snprintf(path, sizeof(path), "%s/%s", dir, name);
    FILE *f = fopen(path, "r");
    if (!f)
        return 0;
    if (fscanf(f, "%d", &value) != 1 || value < 0)
        value = 0;
    fclose(f);
    return value;
}

void update_progress_read(const char *dir, update_progress_t *progress) {
    progress->vtx = read_number(dir, "progress_vtx");
    progress->goggle = read_number(dir, "progress_goggle");
    progress->seconds = read_number(dir, "progress_goggle_secs");
}

int update_command_append(char *dst, size_t size, const char *text) {
    const size_t used = strlen(dst);
    size_t need = used + 4; // space, two quotes, end of string
    for (const char *p = text; *p; p++)
        need += *p == '\'' ? 4 : 1;
    if (need > size) {
        dst[0] = '\0';
        return -1;
    }
    char *out = dst + used;
    *out++ = ' ';
    *out++ = '\'';
    for (const char *p = text; *p; p++) {
        if (*p == '\'') {
            memcpy(out, "'\\''", 4);
            out += 4;
        } else {
            *out++ = *p;
        }
    }
    *out++ = '\'';
    *out = '\0';
    return 0;
}
