#pragma once

#include <stdbool.h>

// A clip is several files that share a name: hdz_0001.ts, hdz_0001.jpg,
// hdz_0001.srt, hdz_0001.ts.star.txt. These act on all of them. Names come from
// a card that other devices write to, so they never go through a shell.

// Returns false if any file could not be removed.
bool clip_files_delete(const char *dir, const char *name);

// Replaces nothing: a file whose new name is taken stays as it is. Returns
// false if any file could not be renamed.
bool clip_files_rename(const char *dir, const char *name, const char *new_name);
