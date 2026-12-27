// A fake pair of goggles for the drivers: I2C buses, UARTs, GPIOs and register
// tools, at the level of the C library. Everything the drivers do is written to
// standard output, one line per kind of access. Sleeping takes no time.
#define _GNU_SOURCE
#undef _FILE_OFFSET_BITS // This file has both open and open64.
#include <errno.h>
#include <fcntl.h>
#include <linux/i2c-dev.h>
#include <linux/i2c.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

#include "goggles.h"

enum { NONE, I2C, UART, FILE_ };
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
static int uart_peers[4];
int (*registers)(int port, int device, int reg);
void (*written)(int port, int device, int reg, int value);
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

static int fake_open(const char *path, int flags, int mode) {
    int kind = !strncmp(path, "/dev/i2c-", 9) ? I2C : !strncmp(path, "/dev/ttyS", 9) ? UART : FILE_;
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
    } else {
        fd = (int)syscall(SYS_memfd_create, "fake", 0);
    }
    if (text)
        syscall(SYS_write, fd, text, strlen(text)), lseek(fd, 0, SEEK_SET);
    fds[fd].kind = kind;
    snprintf(fds[fd].name, sizeof(fds[fd].name), "%s", path);
    return fd;
}

void uart_send(int port, const void *data, size_t size) {
    syscall(SYS_write, uart_peers[port], data, size);
    pause_ms(20);
}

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
    int fd = fake_open(path, *mode == 'r' ? O_RDONLY : O_WRONLY | O_CREAT | O_TRUNC, 0666);
    return fd < 0 ? NULL : fdopen(fd, mode);
}
FILE *fopen64(const char *path, const char *mode) { return fopen(path, mode); }

int close(int fd) {
    if (fd >= 0 && fd < 1024)
        fds[fd].kind = NONE;
    return (int)syscall(SYS_close, fd);
}

ssize_t write(int fd, const void *data, size_t size) {
    const uint8_t *bytes = data;
    if (fd >= 0 && fd < 1024 && fds[fd].kind == UART) {
        for (size_t i = 0; i < size; i++)
            trace(fds[fd].name, "%02x", bytes[i]);
        return (ssize_t)size;
    }
    if (fd >= 0 && fd < 1024 && fds[fd].kind == FILE_ && !strncmp(fds[fd].name, "/sys/", 5)) {
        trace(fds[fd].name, "= %.*s", (int)size, (const char *)data);
        return (ssize_t)size;
    }
    return syscall(SYS_write, fd, data, size);
}

int ioctl(int fd, unsigned long request, ...) {
    va_list args;
    va_start(args, request);
    struct i2c_rdwr_ioctl_data *work = va_arg(args, void *);
    va_end(args);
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

static void slept(long us) { trace("sleep", "%ld", us); }
int usleep(useconds_t us) { return slept(us), 0; }
unsigned sleep(unsigned s) { return slept(s * 1000000L), 0; }
int nanosleep(const struct timespec *t, struct timespec *rest) {
    return slept(t->tv_sec * 1000000 + t->tv_nsec / 1000), 0;
}
int clock_nanosleep(clockid_t clock, int flags, const struct timespec *t, struct timespec *rest) {
    return nanosleep(t, rest);
}

int log_printf(const char *file, const char *func, int line, const int level, const char *format, ...) { return 0; }
