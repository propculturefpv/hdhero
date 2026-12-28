// The log of the app: what gets into the file, what onto the console, and what is
// lost. Prints the lines without their time.

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <log/log.h>

static int out; // the real standard output
static char text[4 << 20];

static size_t load(const char *path) {
    const int fd = open(path, O_RDONLY);
    if (fd < 0) return 0;
    size_t size = 0;
    ssize_t n;
    while ((n = read(fd, text + size, sizeof(text) - 1 - size)) > 0) size += n;
    close(fd);
    text[size] = 0;
    return size;
}

// Each line begins with "YYYY-MM-DD HH:MM:SS.sss ", except those of the log itself.
static void show(const char *name, const char *path) {
    load(path);
    dprintf(out, "== %s\n", name);
    int bad = 0, long_lines = 0;
    char first[200] = "", last[200] = "";
    for (char *line = text, *end; *line; line = end + 1) {
        end = strchr(line, '\n');
        if (!end) {
            dprintf(out, "no end: %s\n", line);
            break;
        }
        *end = 0;
        int y, mo, d, h, mi, s, ms, used = 0;
        if (*line != '[') {
            if (sscanf(line, "%4d-%2d-%2d %2d:%2d:%2d.%3d %n", &y, &mo, &d, &h, &mi, &s, &ms, &used) != 7 || used != 24) bad++;
            if (end[-1] != '\r') bad++;
            else end[-1] = 0;
        }
        const char *rest = line + used;
        if (strstr(rest, "flood")) {
            if (!*first) snprintf(first, sizeof(first), "%.60s", rest);
            snprintf(last, sizeof(last), "%.60s", rest);
            long_lines++;
        } else {
            dprintf(out, "%s\n", rest);
        }
    }
    if (long_lines) dprintf(out, "%d from: %s\nto: %s\n", long_lines, first, last);
    dprintf(out, "%d bad\n", bad);
}

static void settle(void) { usleep(2300 * 1000); }

int main(void) {
    char dir[] = "/tmp/hdlogXXXXXX", console[64], one[64], two[64];
    if (!mkdtemp(dir)) return 1;
    snprintf(console, sizeof(console), "%s/console", dir);
    snprintf(one, sizeof(one), "%s/one.log", dir);
    snprintf(two, sizeof(two), "%s/two.log", dir);
    out = dup(1);
    const int fd = open(console, O_WRONLY | O_CREAT | O_APPEND, 0600);
    dup2(fd, 1);

    // What comes before the file is open is kept for it.
    LOGD("debug %d", 1);
    LOGV("verbose %s", "two");
    LOGI("info %.2f", 3.0);
    LOGW("100%% a%cb", 'x');
    LOGE("bytes \xff\xfe kept");
    log_printf("/a/b/c.c", "f", 7, LOG_LEVEL_FATAL, "fatal");
    log_printf("c.c", "f", 7, LOG_LEVEL_INFO, "%s", "");
    dprintf(out, "open: %d\n", log_file_opened());
    dprintf(out, "nowhere: %d\n", log_file_open("/tmp/none/none.log"));
    dprintf(out, "one: %d ", log_file_open(one)), dprintf(out, "%d\n", log_file_opened()); // in this order
    settle();
    show("one", one);

    // A second file takes over. Too long lines are cut.
    dprintf(out, "two: %d\n", log_file_open(two));
    static char big[3000];
    memset(big, 'a', sizeof(big) - 1);
    LOGI("%s", big);
    settle();
    show("one again", one);
    show("two", two);
    log_file_close();
    log_file_close();
    dprintf(out, "open: %d\n", log_file_opened());

    // More than there is room for, while there is no file.
    memset(big, 'b', 900), big[900] = 0;
    settle();
    truncate(console, 0);
    for (int i = 0; i < 1500; i++) log_printf("t.c", "f", i, LOG_LEVEL_INFO, "flood %04d %s", i, big);
    log_file_open(one);
    settle();
    show("one after the flood", one);

    // A program started by the app must not hold the file: the card would stay busy.
    char command[400];
    snprintf(command, sizeof(command), "ls -l /proc/self/fd | grep -c one.log >&%d", out);
    system(command);
    snprintf(command, sizeof(command), "rm %s %s %s; rmdir %s", console, one, two, dir);
    return system(command) != 0;
}
