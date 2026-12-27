#pragma once

#include <stdarg.h>
#include <stdbool.h>
#include <stdio.h>

bool fs_compare_files(const char *f1, const char *f2);
bool fs_file_exists(const char *filename);
// False only if the file cannot be opened.
bool fs_write_text(const char *filename, const char *text);
long fs_filesize(const char *filename);
const char *fs_basename(const char *path);

// Rust cannot define a function with "...", so this part stays C.
static inline bool fs_printf(const char *filename, const char *fmt, ...) {
    char text[256];
    va_list args;
    va_start(args, fmt);
    vsnprintf(text, sizeof(text), fmt, args);
    va_end(args);
    return fs_write_text(filename, text);
}
