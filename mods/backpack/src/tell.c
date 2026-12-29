// SPDX-License-Identifier: AGPL-3.0-or-later
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "tell.h"

#define LINE 240        /* below PIPE_BUF: whole or not at all */

static int g_on;
static char g_last[FACTS][LINE];

int tells(void) { return g_on; }

/* A reader that hangs must not stop the run */
void tell_on(void) {
    const int flags = fcntl(STDOUT_FILENO, F_GETFL);
    if (flags >= 0) fcntl(STDOUT_FILENO, F_SETFL, flags | O_NONBLOCK);
    memset(g_last, 0, sizeof g_last);
    g_on = 1;
}

static int put_line(const char *fmt, va_list a, char line[LINE]) {
    int n = vsnprintf(line, LINE - 1, fmt, a);
    if (n < 0) return -1;
    if (n > LINE - 2) n = LINE - 2;
    for (int i = 0; i < n; i++) if ((unsigned char)line[i] < ' ') line[i] = ' ';
    line[n] = '\n';
    line[n + 1] = 0;
    return n + 1;
}

void fact(fact_t which, const char *fmt, ...) {
    char line[LINE];
    if (!g_on) return;
    va_list a;
    va_start(a, fmt);
    const int n = put_line(fmt, a, line);
    va_end(a);
    if (n < 0 || !strcmp(line, g_last[which])) return;
    /* the pipe is full: said again the next time */
    if (write(STDOUT_FILENO, line, (size_t)n) == n) memcpy(g_last[which], line, sizeof line);
}

void tell_wish(const char *fmt, ...) {
    char line[LINE];
    if (!g_on) return;
    va_list a;
    va_start(a, fmt);
    const int n = put_line(fmt, a, line);
    va_end(a);
    if (n > 0 && write(STDOUT_FILENO, line, (size_t)n) != n) { /* the radio says each thing three times */ }
}
