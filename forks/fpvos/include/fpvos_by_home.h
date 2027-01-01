/* fpvos_by_home.h: a home screen that runs the whole product also decides when fpvOS starts. The base says so with a file. fpvOS then starts only
 * while the home screen's request names it (one only to listen for the paired air unit starts no session), also when that home screen is missing or was left out: then not at all. Without the file nothing changes.
 *
 * Not asked here: `fpvos_view stock`, which gives DJI its radio back, and the programs for the bench (`join`, `tx-safe`), started by hand.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_BY_HOME_H
#define FPVOS_BY_HOME_H

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#ifndef FPVOS_BY_HOME /* tests have their own */
#define FPVOS_BY_HOME "/vendor/tinkerglass/current/by_home"
#endif
#ifndef FPVOS_BY_HOME_BOOT
#define FPVOS_BY_HOME_BOOT "/proc/sys/kernel/random/boot_id"
#endif
#define FPVOS_BY_HOME_WANT "radio/want" /* in the run folder: boot= seq= source= up= channel= mhz=, a line each */
#define FPVOS_BY_HOME_MOST 512          /* it is shorter */
#define FPVOS_BY_HOME_WHY "Home has not asked for it"

static inline int fpvos_by_home(void) { return access(FPVOS_BY_HOME, F_OK) == 0; }

/* A small file as text. 0, or -1: it cannot be read, or not all of it */
static inline int fpvos_by_home_read(const char *path, char *out, size_t cap) {
    FILE *f = fopen(path, "re");
    if (!f) return -1;
    const size_t n = fread(out, 1, cap, f);
    const int bad = ferror(f) || n >= cap;
    (void)fclose(f);
    out[bad ? 0 : n] = 0;
    return bad ? -1 : 0;
}

/* The first line of that name counts: behind the last one there may be the end of an older, longer request. Its value, or NULL: none, or it is as long
 * as `cap`. *n: its length; *ends: the line has its end */
static inline const char *fpvos_by_home_line(const char *text, const char *name, size_t cap, size_t *n, int *ends) {
    const size_t k = strlen(name);
    for (const char *p = text; *p; p += strcspn(p, "\n"), p += *p == '\n') {
        if (strncmp(p, name, k) != 0 || p[k] != '=') continue;
        *n = strcspn(p + k + 1, "\n");
        *ends = p[k + 1 + *n] == '\n';
        return *n < cap ? p + k + 1 : NULL;
    }
    return NULL;
}

/* What it asks for. NOT_WHOLE: a request of an earlier start of the goggles, a damaged one, one cut short (its line mhz has no end) or none at all: that
 * neither starts nor ends anything. OTHER: for another receiver, or for none. The cases: test/by_home_want.txt, which Home's own reader is tested with, too */
enum { FPVOS_ASKED_NOT_WHOLE = -1, FPVOS_ASKED_OTHER, FPVOS_ASKED_OURS, FPVOS_ASKED_LOOK };
static inline int fpvos_home_asks(const char *run_root) {
    enum { SEQ, SOURCE, UP, CHANNEL, MHZ, BOOT, LINES };
    static const struct { const char *name; size_t cap; } k[LINES] = { { "seq", 16 }, { "source", 24 }, { "up", 16 }, { "channel", 16 }, { "mhz", 16 }, { "boot", 64 } };
    const char *v[LINES];
    char path[320], boot[64], text[FPVOS_BY_HOME_MOST];
    size_t n[LINES];
    int ends = 0;
    if (fpvos_by_home_read(FPVOS_BY_HOME_BOOT, boot, sizeof boot) != 0) return FPVOS_ASKED_NOT_WHOLE;
    boot[strcspn(boot, "\n")] = 0;
    if (!boot[0] || snprintf(path, sizeof path, "%s/" FPVOS_BY_HOME_WANT, run_root) >= (int)sizeof path || fpvos_by_home_read(path, text, sizeof text) != 0) return FPVOS_ASKED_NOT_WHOLE;
    for (int i = 0; i < LINES; i++)
        if (!(v[i] = fpvos_by_home_line(text, k[i].name, k[i].cap, &n[i], &ends)) || (i == MHZ && !ends)) return FPVOS_ASKED_NOT_WHOLE;
    if (n[BOOT] != strlen(boot) || memcmp(v[BOOT], boot, n[BOOT]) != 0 || !strtoul(v[SEQ], NULL, 10) || !n[SOURCE]) return FPVOS_ASKED_NOT_WHOLE;
    if (n[SOURCE] != 5 || memcmp(v[SOURCE], "fpvos", 5) != 0) return FPVOS_ASKED_OTHER;
    return n[CHANNEL] == 5 && !memcmp(v[CHANNEL], "probe", 5) ? FPVOS_ASKED_LOOK : FPVOS_ASKED_OURS;
}

/* 1: fpvOS may start. `listens`: only a look, which never transmits */
static inline int fpvos_home_lets(const char *run_root, int listens) {
    if (!fpvos_by_home()) return 1;
    const int asked = fpvos_home_asks(run_root);
    return asked == FPVOS_ASKED_OURS || (listens && asked == FPVOS_ASKED_LOOK);
}

#endif
