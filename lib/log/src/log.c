#include "log/log.h"

#include <stdarg.h>
#include <stdio.h>

// The rest is in rust/app/src/log.rs. This is C because Rust cannot offer a
// function that takes any number of arguments.
int log_printf(const char *file, const char *func, int line, const int level, const char *fmt, ...) {
    char text[1024];
    va_list args;
    va_start(args, fmt);
    vsnprintf(text, sizeof(text), fmt, args);
    va_end(args);
    log_line(file, func, line, level, text);
    return 0;
}
