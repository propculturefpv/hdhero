#include "util/clip_files.h"

#include <dirent.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#ifndef PATH_MAX
#define PATH_MAX 4096
#endif

// new_name NULL deletes.
static bool for_each_file(const char *dir, const char *name, const char *new_name) {
    const size_t length = strlen(name);
    DIR *d = opendir(dir);
    if (!d)
        return false;

    bool ok = true;
    struct dirent *entry;
    while ((entry = readdir(d))) {
        if (strncmp(entry->d_name, name, length) || entry->d_name[length] != '.')
            continue;
        char from[PATH_MAX], to[PATH_MAX];
        if (snprintf(from, sizeof(from), "%s/%s", dir, entry->d_name) >= (int)sizeof(from)) {
            ok = false;
        } else if (!new_name) {
            ok &= unlink(from) == 0;
        } else {
            ok &= snprintf(to, sizeof(to), "%s/%s%s", dir, new_name, entry->d_name + length) < (int)sizeof(to) &&
                  access(to, F_OK) != 0 && rename(from, to) == 0;
        }
    }
    closedir(d);
    return ok;
}

bool clip_files_delete(const char *dir, const char *name) {
    return for_each_file(dir, name, NULL);
}

bool clip_files_rename(const char *dir, const char *name, const char *new_name) {
    return for_each_file(dir, name, new_name);
}
