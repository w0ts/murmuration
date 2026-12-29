/* give.c: give.h. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#include "give.h"
#include "../radio/radio_obey.h"

enum { KEYS = 8 };
static struct { const char *key; char value[GIVEN_WHY]; } g_said[KEYS];

void given_say(const char *key, const char *fmt, ...) {
    va_list ap;
    int i = 0;
    while (i < KEYS && g_said[i].key && strcmp(g_said[i].key, key)) i++;
    if (i == KEYS) return;
    g_said[i].key = key;
    va_start(ap, fmt);
    vsnprintf(g_said[i].value, sizeof g_said[i].value, fmt, ap);
    va_end(ap);
}

int given_write(const char *path, const char *boot) {
    static char was[GIVEN_MOST];
    char text[GIVEN_MOST] = "";
    int n = snprintf(text, sizeof text, "boot=%s\n", boot);
    for (int i = 0; i < KEYS && g_said[i].key && n < (int)sizeof text; i++) n += snprintf(text + n, sizeof text - (size_t)n, "%s=%s\n", g_said[i].key, g_said[i].value);
    if (n >= (int)sizeof text) return -1;
    if (!strcmp(text, was)) return 0;
    if (radio_text_store(path, text) != 0) return -1;
    memcpy(was, text, sizeof was);
    return 0;
}
