#ifndef _LANGUAGE_H_
#define _LANGUAGE_H_

#include "core/settings.h"

#define LANG_FOLDER          "/mnt/app/language"

typedef enum {
    LANG_ENGLISH_DEFAULT = 0,
    LANG_SIMPLIFIED_CHINESE,
    LANG_RUSSIAN,
    LANG_SPANISH,
    LANG_JAPANESE,
    LANG_GERMAN,
    LANG_END,
} lang_e;

void language_init();
const char *translate_string(const char *str, lang_e lang);

#define _str(string, lang) translate_string(string, lang)
#define _(string)          _str(string, g_setting.language.lang)
#define _lang(string)      _((string))

#endif
