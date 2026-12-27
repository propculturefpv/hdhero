// Deleting or marking a clip touches exactly that clip, whatever its name.
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "util/clip_files.h"

static char dir[] = "/tmp/clip_files.XXXXXX";

static void put(const char *name) {
    char path[512];
    snprintf(path, sizeof(path), "%s/%s", dir, name);
    FILE *file = fopen(path, "w");
    assert(file && fputs(name, file) >= 0 && fclose(file) == 0);
}

static bool has(const char *name) {
    char path[512];
    snprintf(path, sizeof(path), "%s/%s", dir, name);
    return access(path, F_OK) == 0;
}

int main(void) {
    assert(mkdtemp(dir) && chdir(dir) == 0);
    put("hdz_0001.ts"), put("hdz_0001.jpg"), put("hdz_0001.srt"), put("hdz_0001.ts.star.txt");
    put("hdz_00011.ts"), put("flight.ts"), put("my flight.mp4"), put("$(touch pwned);x.mp4");

    assert(clip_files_rename(dir, "hdz_0001", "hot_hdz_0001"));
    assert(has("hot_hdz_0001.ts") && has("hot_hdz_0001.jpg") && has("hot_hdz_0001.srt") && has("hot_hdz_0001.ts.star.txt"));
    assert(!has("hdz_0001.ts") && has("hdz_00011.ts"));

    // Never over another recording.
    put("hdz_0001.ts");
    assert(!clip_files_rename(dir, "hdz_0001", "hot_hdz_0001") && has("hdz_0001.ts"));

    assert(clip_files_delete(dir, "my flight"));
    assert(!has("my flight.mp4") && has("flight.ts"));
    assert(clip_files_delete(dir, "$(touch pwned);x"));
    assert(!has("$(touch pwned);x.mp4") && !has("pwned"));
    assert(clip_files_delete(dir, "hot_hdz_0001") && !has("hot_hdz_0001.ts.star.txt"));

    assert(clip_files_delete(dir, "hdz_0001") && clip_files_delete(dir, "hdz_00011") && clip_files_delete(dir, "flight"));
    assert(rmdir(dir) == 0);
    puts("clip files: all checks passed");
    return 0;
}
