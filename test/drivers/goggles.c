// A fake pair of goggles for the drivers: I2C buses, UARTs, GPIOs and register
// tools, at the level of the C library. Everything the drivers do is written to
// standard output, one line per kind of access. Sleeping takes no time.
#define _GNU_SOURCE
#undef _FILE_OFFSET_BITS // This file has both open and open64.
#include <errno.h>
#include <fcntl.h>
#include <linux/fb.h>
#include <linux/i2c-dev.h>
#include <linux/i2c.h>
#include <linux/input.h>
#include <linux/rtc.h>
#include <linux/sockios.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

#include "goggles.h"

enum { NONE, I2C, UART, FILE_, RTC, INPUT, SCREEN };
static struct {
    int kind;
    char name[80];
} fds[1024];
static struct {
    char name[80], text[128];
} files[16];
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static char last[80];
static uint32_t noise = 1;
static int fixed_register = -1, fixed_value;
static int uart_peers[4], input_peers[4];
static long rtc_times[5] = {-2, -2, -2, -2, -2};
static long skipped, wall_offset;
static const char root[] = "root";
int (*registers)(int port, int device, int reg);
void (*written)(int port, int device, int reg, int value);
void (*commanded)(int port, int command, int value);
void (*pin)(int number, bool high);
void (*logged)(const char *text);
void (*sleeping)(long us);
bool tracing = true;

// Accesses to the same place follow each other on one line.
void trace(const char *place, const char *format, ...) {
    va_list args;
    if (!tracing)
        return;
    pthread_mutex_lock(&lock);
    if (strcmp(place, last)) {
        printf("\n%s", place);
        snprintf(last, sizeof(last), "%s", place);
    }
    putchar(' ');
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    pthread_mutex_unlock(&lock);
}

void story(const char *name) {
    printf("\n\n== %s", name);
    last[0] = '\0';
}

void set_noise(uint32_t seed) {
    noise = seed;
    fixed_register = -1;
}

void set_register(int reg, int value) {
    fixed_register = reg;
    fixed_value = value;
}

void set_file(const char *name, const char *text) {
    for (unsigned i = 0; i < sizeof(files) / sizeof(*files); i++)
        if (!files[i].name[0] || !strcmp(files[i].name, name)) {
            snprintf(files[i].name, sizeof(files[i].name), "%s", name);
            snprintf(files[i].text, sizeof(files[i].text), "%s", text ? text : "");
            return;
        }
    abort();
}

static const char *find_file(const char *name) {
    for (unsigned i = 0; i < sizeof(files) / sizeof(*files); i++)
        if (!strcmp(files[i].name, name) && files[i].text[0])
            return files[i].text;
    return NULL;
}

// Where a file of the goggles is in this test.
static const char *own_path(const char *path, char *buffer, size_t size) {
    if (strncmp(path, "/etc/vclk", 9) && strncmp(path, "/etc/pclk", 9) && strncmp(path, "/mnt/extsd/", 11))
        return path;
    snprintf(buffer, size, "%s/%s", root, strrchr(path, '/') + 1);
    if (!strncmp(path, "/mnt/extsd/", 11))
        snprintf(buffer, size, "%s/card_%s", root, strrchr(path, '/') + 1);
    return buffer;
}

void clear_files(void) {
    static const char *const names[] = {"vclk_phase.cfg", "pclk_phase.cfg", "card_vclk_phase_inv.txt", "card_vclk_phase_dump.cfg", "card_pclk_phase_dump.cfg"};
    char path[100];
    mkdir(root, 0777);
    for (unsigned i = 0; i < sizeof(names) / sizeof(*names); i++) {
        snprintf(path, sizeof(path), "%s/%s", root, names[i]);
        unlink(path);
    }
}

void put_file(const char *name, const char *text) {
    char path[100];
    int fd = (int)syscall(SYS_openat, AT_FDCWD, own_path(name, path, sizeof(path)), O_WRONLY | O_CREAT | O_TRUNC, 0666);
    if (fd < 0 || syscall(SYS_write, fd, text, strlen(text)) < 0)
        abort();
    syscall(SYS_close, fd);
}

void show_file(const char *name) {
    char text[2048], path[100];
    int fd = (int)syscall(SYS_openat, AT_FDCWD, own_path(name, path, sizeof(path)), O_RDONLY, 0);
    ssize_t size = fd < 0 ? 0 : syscall(SYS_read, fd, text, sizeof(text) - 1);
    trace(name, "%s\n%.*s", fd < 0 ? "missing" : "", (int)size, text);
    if (fd >= 0)
        syscall(SYS_close, fd);
}

void skip_time(long seconds) { skipped += seconds; }
static long skipped_us;
void skip_us(long us) { skipped_us += us; }
static bool frozen;
void freeze_time(void) { frozen = true; }
void set_rtc(int index, long seconds) { rtc_times[index] = seconds; }

static int clock_now(clockid_t clock, struct timespec *now) {
    int result = (int)syscall(SYS_clock_gettime, clock, now);
    if (frozen) *now = (struct timespec){1000, 0};
    long ns = now->tv_nsec + skipped_us % 1000000 * 1000;
    now->tv_nsec = ns % 1000000000;
    now->tv_sec += ns / 1000000000 + skipped_us / 1000000;
    now->tv_sec += skipped + (clock == CLOCK_REALTIME ? wall_offset : 0);
    return result;
}
int clock_gettime(clockid_t clock, struct timespec *now) { return clock_now(clock, now); }
int gettimeofday(struct timeval *now, void *zone) {
    struct timespec t;
    clock_now(CLOCK_REALTIME, &t);
    now->tv_sec = t.tv_sec;
    now->tv_usec = t.tv_nsec / 1000;
    return 0;
}
void set_wall_clock(long seconds) {
    struct timespec t;
    clock_now(CLOCK_REALTIME, &t);
    wall_offset += seconds - t.tv_sec;
}
int settimeofday(const struct timeval *t, const struct timezone *zone) {
    trace("clock", "= %ld.%06ld", (long)t->tv_sec, (long)t->tv_usec);
    return 0;
}

void input_event(int index, long us, int type, int code, int value) {
    struct input_event event = {.type = type, .code = code, .value = value};
    event.input_event_sec = us / 1000000;
    event.input_event_usec = us % 1000000;
    syscall(SYS_write, input_peers[index], &event, sizeof(event));
}

static int fake_open(const char *path, int flags, int mode) {
    char own[100];
    if (own_path(path, own, sizeof(own)) == own)
        return (int)syscall(SYS_openat, AT_FDCWD, own, flags, mode);
    if (!strncmp(path, "/dev/rtc", 8)) {
        const int index = path[8] ? path[8] - '0' : 4;
        trace("rtc", "open %d for %s", index, flags & O_WRONLY ? "writing" : "reading");
        if (rtc_times[index] == -2) {
            errno = ENOENT;
            return -1;
        }
    }
    int kind = !strncmp(path, "/dev/i2c-", 9) ? I2C : !strncmp(path, "/dev/ttyS", 9) ? UART
               : !strncmp(path, "/dev/rtc", 8)              ? RTC
               : !strncmp(path, "/dev/input/event", 16)     ? INPUT
               : !strncmp(path, "/dev/fb", 7)               ? SCREEN
                                                            : FILE_;
    if (kind == FILE_ && strncmp(path, "/sys/", 5) && !find_file(path) && strncmp(path, "/dev/mem", 8))
        return (int)syscall(SYS_openat, AT_FDCWD, path, flags, mode);
    const char *text = find_file(path);
    if (kind == FILE_ && !text && (flags & O_ACCMODE) == O_RDONLY) {
        errno = ENOENT;
        return -1;
    }
    int fd;
    if (kind == UART) {
        int ends[2];
        if (socketpair(AF_UNIX, SOCK_STREAM, 0, ends))
            abort();
        fd = ends[0];
        uart_peers[path[9] - '0'] = ends[1];
    } else if (kind == INPUT) {
        int ends[2];
        if (socketpair(AF_UNIX, SOCK_STREAM, 0, ends))
            abort();
        fd = ends[0];
        input_peers[path[16] - '0'] = ends[1];
    } else {
        fd = (int)syscall(SYS_memfd_create, "fake", 0);
        if (kind == SCREEN && ftruncate(fd, 64 * 32 * 4))
            abort();
    }
    if (text)
        syscall(SYS_write, fd, text, strlen(text)), lseek(fd, 0, SEEK_SET);
    fds[fd].kind = kind;
    snprintf(fds[fd].name, sizeof(fds[fd].name), "%s", path);
    return fd;
}

// Until the other side has read everything, and some time to deal with it.
static void wait_until_read(int fd, int ms) {
    for (int left = 1, tries = 0; tries < 5000 && !syscall(SYS_ioctl, fd, SIOCOUTQ, &left) && left; tries++)
        pause_ms(1);
    pause_ms(ms);
}

void uart_send(int port, const void *data, size_t size) {
    syscall(SYS_write, uart_peers[port], data, size);
    wait_until_read(uart_peers[port], 20);
}

void input_read(int index) { wait_until_read(input_peers[index], 5); }

void pause_ms(int ms) {
    struct timespec t = {ms / 1000, ms % 1000 * 1000000L};
    syscall(SYS_nanosleep, &t, NULL);
}

int open(const char *path, int flags, ...) {
    va_list args;
    va_start(args, flags);
    int mode = flags & O_CREAT ? va_arg(args, int) : 0;
    va_end(args);
    return fake_open(path, flags, mode);
}

int open64(const char *path, int flags, ...) {
    va_list args;
    va_start(args, flags);
    int mode = flags & O_CREAT ? va_arg(args, int) : 0;
    va_end(args);
    return fake_open(path, flags, mode);
}

// C drivers read these files with stdio.
FILE *fopen(const char *path, const char *mode) {
    int flags = strchr(mode, '+') ? O_RDWR : *mode == 'r' ? O_RDONLY : O_WRONLY;
    if (*mode != 'r')
        flags |= O_CREAT | (*mode == 'a' ? O_APPEND : O_TRUNC) | (strchr(mode, 'x') ? O_EXCL : 0);
    int fd = fake_open(path, flags, 0666);
    return fd < 0 ? NULL : fdopen(fd, mode);
}
FILE *fopen64(const char *path, const char *mode) { return fopen(path, mode); }

int close(int fd) {
    if (fd >= 0 && fd < 1024)
        fds[fd].kind = NONE;
    return (int)syscall(SYS_close, fd);
}

// A command is aa 55, how many bytes follow, and those.
static void uart_byte(int port, uint8_t byte) {
    static uint8_t frame[4][32];
    static unsigned have[4];
    if (have[port] < sizeof(frame[port]))
        frame[port][have[port]] = byte;
    have[port]++;
    if ((have[port] == 1 && byte != 0xaa) || (have[port] == 2 && byte != 0x55))
        have[port] = 0;
    if (have[port] > 3 && have[port] == 3u + frame[port][2]) {
        have[port] = 0;
        if (commanded)
            commanded(port, frame[port][3], frame[port][2] > 1 ? frame[port][4] : 0);
    }
}

ssize_t write(int fd, const void *data, size_t size) {
    const uint8_t *bytes = data;
    if (fd >= 0 && fd < 1024 && fds[fd].kind == UART) {
        for (size_t i = 0; i < size; i++) {
            trace(fds[fd].name, "%02x", bytes[i]);
            uart_byte(fds[fd].name[9] - '0', bytes[i]);
        }
        return (ssize_t)size;
    }
    if (fd >= 0 && fd < 1024 && fds[fd].kind == FILE_ && !strncmp(fds[fd].name, "/sys/", 5)) {
        int number;
        trace(fds[fd].name, "= %.*s", (int)size, (const char *)data);
        if (pin && sscanf(fds[fd].name, "/sys/class/gpio/gpio%d/", &number) == 1 && strstr(fds[fd].name, "/value"))
            pin(number, bytes[0] == '1');
        return (ssize_t)size;
    }
    return syscall(SYS_write, fd, data, size);
}

static int other_ioctl(int fd, uint32_t request, void *data) {
    if (fds[fd].kind == RTC) {
        const int index = fds[fd].name[8] ? fds[fd].name[8] - '0' : 4;
        struct tm t;
        time_t now = rtc_times[index];
        if (now == -1) {
            trace("rtc", "%d fails", index);
            errno = EIO;
            return -1;
        }
        if (request == RTC_RD_TIME) {
            gmtime_r(&now, &t);
            memset(data, 0x55, sizeof(struct rtc_time));
            memcpy(data, &t, 6 * sizeof(int)); // The same fields in the same order.
        } else {
            const struct rtc_time *r = data;
            trace("rtc", "%d = %d-%d-%d %d:%d:%d", index, r->tm_year, r->tm_mon, r->tm_mday, r->tm_hour, r->tm_min, r->tm_sec);
        }
        return 0;
    }
    if (fds[fd].kind == INPUT) {
        trace(fds[fd].name, "clock %d", *(const int *)data);
        return request == EVIOCSCLOCKID ? 0 : -1;
    }
    struct fb_var_screeninfo *var = data;
    struct fb_fix_screeninfo *fix = data;
    switch (request) {
    case FBIOGET_VSCREENINFO:
        memset(var, 0, sizeof(*var));
        var->xres = 64, var->yres = 16, var->bits_per_pixel = 32, var->yoffset = 7;
        return 0;
    case FBIOGET_FSCREENINFO:
        memset(fix, 0, sizeof(*fix));
        fix->smem_len = 64 * 32 * 4;
        return 0;
    case FBIOPAN_DISPLAY:
        trace(fds[fd].name, "show line %u, changed %u %u %u %u", var->yoffset, var->reserved[0], var->reserved[1], var->reserved[2], var->reserved[3]);
        return 0;
    }
    trace(fds[fd].name, "%x %ld bytes", request, (long)(((char **)data)[1] - ((char **)data)[0]));
    return 0;
}

int ioctl(int fd, unsigned long request, ...) {
    va_list args;
    va_start(args, request);
    struct i2c_rdwr_ioctl_data *work = va_arg(args, void *);
    va_end(args);
    if (fd >= 0 && fd < 1024 && (fds[fd].kind == RTC || fds[fd].kind == INPUT || fds[fd].kind == SCREEN))
        return other_ioctl(fd, (uint32_t)request, work);
    if ((uint32_t)request != I2C_RDWR || fds[fd].kind != I2C)
        return (int)syscall(SYS_ioctl, fd, request, work);
    char place[32];
    const struct i2c_msg *first = &work->msgs[0];
    snprintf(place, sizeof(place), "i2c%s:%02x", fds[fd].name + 9, first->addr);
    if (work->nmsgs == 1) {
        char text[1100] = "", *end = text;
        for (int i = 1; i < first->len; i++) {
            end += sprintf(end, "%02x", first->buf[i]);
            if (written)
                written(place[3] - '0', first->addr, first->buf[0] + i - 1, first->buf[i]);
        }
        trace(place, "%02x=%s", first->buf[0], text);
        return 1;
    }
    const uint8_t reg = first->buf[0];
    uint8_t *data = work->msgs[1].buf;
    for (int i = 0; i < work->msgs[1].len; i++) {
        noise = noise * 1103515245 + 12345;
        const int known = registers ? registers(place[3] - '0', first->addr, reg) : -1;
        data[i] = known >= 0 ? known : reg == fixed_register ? fixed_value : (uint8_t)(noise >> 16);
    }
    trace(place, "%02x?%d", reg, work->msgs[1].len);
    return 2;
}

int tcgetattr(int fd, struct termios *t) {
    memset(t, 0, sizeof(*t));
    return 0;
}
int tcsetattr(int fd, int when, const struct termios *t) {
    trace(fds[fd].name, "[iflag %x oflag %x cflag %x lflag %x speed %d %d min %d time %d]", t->c_iflag, t->c_oflag,
          t->c_cflag, t->c_lflag, cfgetispeed(t), cfgetospeed(t), t->c_cc[VMIN], t->c_cc[VTIME]);
    return 0;
}
int tcflush(int fd, int queue) { return 0; }

int system(const char *command) {
    trace("$", "%s;", command);
    return 0;
}

static void slept(long us) {
    trace("sleep", "%ld", us);
    if (sleeping) sleeping(us);
}
int usleep(useconds_t us) { return slept(us), 0; }
unsigned sleep(unsigned s) { return slept(s * 1000000L), 0; }
int nanosleep(const struct timespec *t, struct timespec *rest) {
    return slept(t->tv_sec * 1000000 + t->tv_nsec / 1000), 0;
}
int clock_nanosleep(clockid_t clock, int flags, const struct timespec *t, struct timespec *rest) {
    return nanosleep(t, rest);
}

int log_printf(const char *file, const char *func, int line, const int level, const char *format, ...) {
    char text[512];
    va_list args;
    if (logged) {
        va_start(args, format);
        vsnprintf(text, sizeof(text), format, args);
        va_end(args);
        logged(text);
    }
    return 0;
}
void log_line(const char *file, const char *func, int line, int level, const char *text) { log_printf(file, func, line, level, "%s", text); }
