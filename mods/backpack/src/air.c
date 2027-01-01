// SPDX-License-Identifier: AGPL-3.0-or-later
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

#include "air.h"
#include "owner.h"
#include "tg_dji.h"

static char g_beside_run[200];                 /* the mod's */
void air_start(const char *run) { snprintf(g_beside_run, sizeof g_beside_run, "%s", run); }

/* The text of a file: 1, 0 there is none, -1 it cannot be read */
static int text_of(const char *path, char *out, size_t n) {
    out[0] = 0;
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno == ENOENT ? 0 : -1;
    const ssize_t k = read(fd, out, n - 1);
    close(fd);
    out[k > 0 ? k : 0] = 0;
    return k < 0 ? -1 : 1;
}

/* The value of a line key=, without its end; "" when there is none */
static const char *value(const char *text, const char *key, char *out, size_t n) {
    const size_t kl = strlen(key);
    out[0] = 0;
    for (const char *l = text; *l; l += strcspn(l, "\n"), l += *l == '\n')
        if (!strncmp(l, key, kl) && l[kl] == '=') {
            const char *v = l + kl + 1;
            snprintf(out, n, "%.*s", (int)strcspn(v, "\n"), v);
            break;
        }
    return out;
}

/* A number, or -1 */
static long number(const char *text, const char *key) {
    char v[24], *end;
    value(text, key, v, sizeof v);
    const long x = strtol(v, &end, 10);
    return !*v || *end ? -1 : x;
}

static int boot_id(char *out, size_t n) {
    const size_t k = owner_boot_id(out, n);
    out[strcspn(out, "\n")] = 0;
    return k && *out;
}

#define NOT_KNOWN "DJI link not known"

int air_dji_clear(const char **why) {
    char p[260], text[512], boot[64], said[64];
    snprintf(p, sizeof p, "%s/../radio/dji", g_beside_run);
    *why = NOT_KNOWN;
    if (text_of(p, text, sizeof text) != 1) return 0;
    (void)tg_dji_weigh(text, tg_dji_now_ms());      /* an old word may warn, never clear */
    if (!boot_id(boot, sizeof boot) || strcmp(value(text, "boot", said, sizeof said), boot)) return 0;
    const long pid = number(text, "pid"), linked = number(text, "linked"), armed = number(text, "armed"), lost = number(text, "lost");
    const int surely = number(text, "aloft") > 0;      /* it was armed when its link went, and nobody has answered for it */
    if (pid <= 1 || (kill((pid_t)pid, 0) && errno == ESRCH)) return 0;
    if (armed == 1) *why = "DJI drone armed";
    else if (linked == 1) *why = "DJI drone connected";
    else if (linked == 0 && lost > 0 && surely) *why = "DJI drone lost while armed";
    else if (linked == 0 && lost > 0) return 1;
    else if (linked == 0 && lost == 0 && armed == 0) return 1;
    return 0;
}

/* The receivers' folders in one of data/ and run/: 0 none of them runs or is armed */
static int busy_in(const char *above, const char *boot, const char **why) {
    DIR *d = opendir(above);
    if (!d) return errno != ENOENT;
    int busy = 0;
    for (const struct dirent *e; !busy && (e = readdir(d)); ) {
        if (e->d_name[0] == '.' || !strcmp(e->d_name, "backpack")) continue;
        char p[520], mark[80];
        snprintf(p, sizeof p, "%s/%s/flying", above, e->d_name);
        if (access(p, F_OK) == 0 || (errno != ENOENT && errno != ENOTDIR)) { *why = "Drone armed"; busy = 1; break; }
        snprintf(p, sizeof p, "%s/%s/radio", above, e->d_name);     /* this start's id while its firmware is on the radio */
        const int fd = open(p, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        if (fd >= 0) { close(fd); continue; }                       /* a folder of that name is no mark */
        if (errno == ENOENT || (errno == ENOTDIR && access(p, F_OK) && errno == ENOTDIR)) continue;
        const int got = text_of(p, mark, sizeof mark);
        mark[strcspn(mark, "\n")] = 0;
        busy = got < 0 || (got == 1 && !strcmp(mark, boot));
    }
    closedir(d);
    return busy;
}

int air_ground(const char **why) {
    char p[260], text[512], boot[64], said[64];
    if (!air_dji_clear(why)) return 0;
    *why = "Receiver is running";
    if (!boot_id(boot, sizeof boot)) return 0;
    snprintf(p, sizeof p, "%s/..", g_beside_run);
    if (busy_in(p, boot, why)) return 0;
    snprintf(p, sizeof p, "%s/../../data", g_beside_run);
    if (busy_in(p, boot, why)) return 0;
    /* one that Home has just asked for */
    snprintf(p, sizeof p, "%s/../radio/want", g_beside_run);
    const int got = text_of(p, text, sizeof text);
    if (got < 0) return 0;
    if (got == 1) {
        const char *b = value(text, "boot", said, sizeof said);
        if (!*b || !strcmp(b, boot)) { if (strcmp(value(text, "source", said, sizeof said), "none")) return 0; }
    }
    return 1;
}

int air_may_change(void) {
    const char *why;
    return air_ground(&why);
}

int air_still_clear(int *unknown, const char **why) {
    const int clear = air_dji_clear(why);
    if (clear || strcmp(*why, NOT_KNOWN)) { *unknown = 0; return clear; }
    return !(*unknown)++;
}

int air_may_send(void) {
    static int unknown;                 /* only the guard asks, or the loop when there is no guard */
    const char *why;
    return air_still_clear(&unknown, &why);
}
