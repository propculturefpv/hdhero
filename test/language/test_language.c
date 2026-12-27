// Every text in the language files is translated, and others stay as they are.
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include <minIni.h>

#include "lang/language.h"

setting_t g_setting;
int log_printf(const char *file, const char *func, int line, const int level, const char *format, ...) { return 0; }
void log_line(const char *file, const char *func, int line, int level, const char *text) {}

// The files are in the source tree here. One of them is missing.
static const char *source(const char *path) {
    static char text[200];
    assert(!strncmp(path, LANG_FOLDER "/", strlen(LANG_FOLDER) + 1));
    snprintf(text, sizeof(text), "../../mkapp/app/language/%s", path + strlen(LANG_FOLDER) + 1);
    return strstr(path, "ru_ru") ? "missing" : text;
}

static int entries;
static char seen[400][256];
static int check(const char *section, const char *key, const char *value, void *language) {
    bool again = false; // The files have a few texts twice. The first one counts.
    for (int i = 0; i < entries; i++)
        again |= !strcmp(seen[i], key);
    assert(entries < 400);
    snprintf(seen[entries++], sizeof(seen[0]), "%s", key);
    assert(again || !strcmp(translate_string(key, *(lang_e *)language), value));
    return 1;
}

int __real_ini_browse(INI_CALLBACK callback, void *data, const char *path);
int __wrap_ini_browse(INI_CALLBACK callback, void *data, const char *path) {
    return __real_ini_browse(callback, data, source(path));
}

int main(void) {
    static const char *files[LANG_END] = {[LANG_SIMPLIFIED_CHINESE] = "zh_hans", [LANG_SPANISH] = "es_es",
                                          [LANG_JAPANESE] = "ja_jp", [LANG_GERMAN] = "de_de"};
    const char *text = "Scan Now";
    assert(translate_string(text, LANG_GERMAN) == text); // Too early.
    language_init();
    for (lang_e i = 0; i < LANG_END; i++) {
        char path[100];
        snprintf(path, sizeof(path), LANG_FOLDER "/%s.ini", files[i]);
        entries = 0;
        assert(!files[i] || (__real_ini_browse(check, &i, source(path)) && entries > 250));
        assert(translate_string("not in any file", i)[0] == 'n');
    }
    // English, a language without a file, and one that does not exist.
    assert(translate_string(text, LANG_ENGLISH_DEFAULT) == text);
    assert(translate_string(text, LANG_RUSSIAN) == text && translate_string(text, LANG_END) == text);
    puts("language: all translations found");
    return 0;
}
