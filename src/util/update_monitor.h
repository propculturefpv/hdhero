#pragma once

#include <stdbool.h>
#include <stddef.h>

// Results of running a firmware update script. See the exit statuses in
// mkapp/app/script/update_goggle2.sh.
typedef enum {
    UPDATE_FAILED = 0,     // refused or failed; nothing was changed
    UPDATE_DONE = 1,       // finished and checked
    UPDATE_NOT_FOUND = 2,  // no firmware file
    UPDATE_AMBIGUOUS = 3,  // more than one firmware file
    UPDATE_INCOMPLETE = 4, // failed part way; the goggles need another try
} update_result_t;

typedef struct {
    int vtx;     // percent
    int goggle;  // step reported by the update script: 0, 1, 6, 45 or 100
    int seconds; // how long the current step should take, 0 if unknown
} update_progress_t;

// Run a shell command to its end and work out what happened. Blocks until the
// command has exited, so UPDATE_DONE means there is no work left to do.
update_result_t update_monitor_run(const char *command);

// Whether the flash is still half updated after a run that ended in `result`.
// Only a finished update clears it: a second try that is refused before it
// touches anything changes nothing about the first.
bool update_still_incomplete(bool before, update_result_t result);

// Read the progress files the update scripts write to `dir` ("/tmp"). Missing
// or damaged files read as 0.
void update_progress_read(const char *dir, update_progress_t *progress);

// Append `text` to the command in `dst` as one quoted shell argument, after a
// space. Returns 0, or -1 if it does not fit; dst is then left empty.
int update_command_append(char *dst, size_t size, const char *text);
