/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_switch.h: which of the two builds of this program runs. Both come from the same sources: `analog_view` as delivered, and
 * `analog_view_side` with the scanners of side.h in it, which needs the radio's two images built with them.
 *
 * The service is started as analog_view, always. While SCAN_BESIDE_ON (settings.h) is 0 it stays that. Else only when Analog's settings ask for a scanner (scan_beside, on as delivered;
 * scan_direct=1 or 2, off; both hidden) and all three files are there does it become the other one, before it has touched anything. So with scan_beside=0
 * not one byte of the scanners runs, on the goggles or in the radio. A radio left with the other build's images answers its ping with
 * another number (IQP_PROTO) and is loaded anew.
 */
#ifndef TG_ANALOG_SIDE_SWITCH_H
#define TG_ANALOG_SIDE_SWITCH_H
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define SIDE_HOOK    "radio_hook_side.bin"
#define SIDE_CP_HOOK "cp_hook_side.bin"
#define SIDE_USUAL   "radio_hook.bin"
#define SIDE_OFF     "side-off"             /* in Analog's run folder: the other program failed in this start of the goggles, whose name is in it */
#define SIDE_TRY     "side-try"             /* there too: how often it was started and has not yet ended well */
#define SIDE_OUT     "side-out"             /* and: antennas 0 and 1 are out of the picture until the radio is loaded again */
#define SIDE_SENDS   "side-sends"           /* and: antennas 0 and 1 are away for a scan, or its chip or a transmitter was not found as before: the radio is to be loaded again first */
#define SIDE_INDIRECT "side-indirect"       /* so the chips are not tuned directly any more until the goggles start again */
#define SIDE_MOST    2

static inline void side_boot(char *out, size_t cap)
{
    FILE *const f = fopen("/proc/sys/kernel/random/boot_id", "re");
    out[0] = 0;
    if (f && fgets(out, (int)cap, f)) out[strcspn(out, "\n")] = 0;
    if (f) fclose(f);
}
/* Words in Analog's run folder, one line a file. 0, or -1 */
static inline int side_put(const char *dir, const char *name, const char *text)
{
    char path[320];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    FILE *const f = fopen(path, "we");
    if (!f) return -1;
    const int wrote = fprintf(f, "%s\n", text) > 0;
    return fclose(f) == 0 && wrote ? 0 : -1;
}
/* The line: "" when there is none, or it is not from this start of the goggles; `rest` is what follows their name */
static inline int side_get(const char *dir, const char *name, const char *boot, char *rest, size_t cap)
{
    char path[320], said[96] = "";
    const size_t n = strlen(boot);
    if (cap) rest[0] = 0;
    snprintf(path, sizeof path, "%s/%s", dir, name);
    FILE *const f = fopen(path, "re");
    if (!f) return 0;
    if (fgets(said, sizeof said, f)) said[strcspn(said, "\n")] = 0;
    fclose(f);
    if (!n || strncmp(said, boot, n) || (said[n] && said[n] != ' ')) return 0;
    if (cap) snprintf(rest, cap, "%s", said + n);
    return 1;
}
static inline void side_unmark(const char *dir, const char *name)
{
    char path[320];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    unlink(path);
}
static inline int side_off(const char *dir, const char *boot) { return side_get(dir, SIDE_OFF, boot, NULL, 0); }
static inline int side_off_say(const char *dir, const char *boot) { return side_put(dir, SIDE_OFF, boot); }
static inline int side_marked(const char *dir, const char *name)
{
    char boot[64];
    side_boot(boot, sizeof boot);
    return side_get(dir, name, boot, NULL, 0);
}
static inline int side_mark(const char *dir, const char *name)
{
    char boot[64];
    side_boot(boot, sizeof boot);
    if (boot[0] && side_put(dir, name, boot) == 0) return 0;
    fprintf(stderr, "service: %s cannot be written\n", name);
    return -1;
}

/* When there was a clear picture on this channel, CLOCK_MONOTONIC in ms, for the next viewer: this one can end in flight. In a folder that no
 * power-off survives */
static inline void side_seen_keep(const char *dir, int mhz, int64_t at)
{
    char path[320], tmp[330];
    snprintf(path, sizeof path, "%s/side-seen-%d", dir, mhz);
    snprintf(tmp, sizeof tmp, "%s.new", path);
    FILE *f = fopen(tmp, "w");
    if (!f) return;
    const int bad = fprintf(f, "%lld\n", (long long)at) < 0;
    if (fclose(f) != 0 || bad || rename(tmp, path) != 0) unlink(tmp);
}
static inline int64_t side_seen(const char *dir, int mhz, int64_t now)
{
    char path[320];
    long long at = 0;
    snprintf(path, sizeof path, "%s/side-seen-%d", dir, mhz);
    FILE *f = fopen(path, "r");
    if (!f) return 0;
    const int n = fscanf(f, "%lld", &at);
    fclose(f);
    return n == 1 && at > 0 && at <= now ? at : 0;
}

/* The other program is about to be started. 0: it may be. It says side_well() when it ends as it should; one that did not, SIDE_MOST times,
 * crashed or never came up, and stays off. A word that cannot be kept: it is not started, or it could fail for ever */
static inline int side_try(const char *dir, const char *boot)
{
    char said[32], line[96];
    side_get(dir, SIDE_TRY, boot, said, sizeof said);
    const int n = atoi(said);
    if (n >= SIDE_MOST) {
        side_unmark(dir, SIDE_TRY);
        fprintf(stderr, "service: the background scan's program ended %d times without a word, it stays off\n", n);
        if (side_off_say(dir, boot) != 0) fprintf(stderr, "service: %s cannot be written\n", SIDE_OFF);
        return -1;
    }
    snprintf(line, sizeof line, "%s %d", boot, n + 1);
    if (boot[0] && side_put(dir, SIDE_TRY, line) == 0) return 0;
    fprintf(stderr, "service: %s cannot be written, no background scan\n", SIDE_TRY);
    return -1;
}
static inline void side_well(const char *dir) { side_unmark(dir, SIDE_TRY); }

/* The file `name` in the directory of `path`. 0, or -1: no directory, or too long */
static inline int side_beside(const char *path, const char *name, char *out, size_t cap)
{
    const char *const slash = strrchr(path, '/');
    const int n = slash ? snprintf(out, cap, "%.*s%s", (int)(slash + 1 - path), path, name) : -1;
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

/* The other program and its hook, when all it needs is there */
static inline int side_files(const char *self, const char *hook, char *view, char *side_hook, size_t cap)
{
    char cp[320];
    const char *const name = strrchr(self, '/');
    const int n = name ? snprintf(view, cap, "%s_side", self) : -1;
    return n > 0 && (size_t)n < cap && side_beside(hook, SIDE_HOOK, side_hook, cap) == 0 && side_beside(hook, SIDE_CP_HOOK, cp, sizeof cp) == 0 &&
           access(view, X_OK) == 0 && access(side_hook, R_OK) == 0 && access(cp, R_OK) == 0 ? 0 : -1;
}

/* The usual program and hook, from the other one's */
static inline int side_usual(const char *self, const char *hook, char *view, char *usual, size_t cap)
{
    const size_t n = strlen(self), k = sizeof "_side" - 1;
    if (n <= k || n >= cap || strcmp(self + n - k, "_side")) return -1;
    snprintf(view, cap, "%.*s", (int)(n - k), self);
    return side_beside(hook, SIDE_USUAL, usual, cap);
}

/* From the other program to the usual one, until the goggles are switched off. The service calls it with no child left; the radio stays noted as
 * Analog's, so the usual one takes over as after a killed service and loads it anew. Comes back only when that is not possible */
static inline void side_plain(const char *hook, const char *dir)
{
    char self[300], view[320], usual[320], boot[64];
    const ssize_t k = readlink("/proc/self/exe", self, sizeof self - 1);
    self[k > 0 ? k : 0] = 0;
    side_boot(boot, sizeof boot);
    if (side_usual(self, hook, view, usual, sizeof view) != 0 || access(view, X_OK) != 0 || access(usual, R_OK) != 0 || side_off_say(dir, boot) != 0) return;
    char *const argv[] = { view, (char *)"serve", usual, NULL };
    execv(view, argv);
}

/* Comes back only when the other program cannot be started or failed before: then this one goes on, without a scanner. dir: Analog's run folder */
static inline void side_become(const char *hook, const char *dir)
{
    char self[300], view[320], side_hook[320], boot[64];
    side_boot(boot, sizeof boot);
    if (side_off(dir, boot)) { fprintf(stderr, "service: the background scan failed since the goggles were switched on, it stays off\n"); return; }
    const ssize_t k = readlink("/proc/self/exe", self, sizeof self - 1);
    self[k > 0 ? k : 0] = 0;
    if (side_files(self, hook, view, side_hook, sizeof view) == 0) {
        if (side_try(dir, boot) != 0) return;
        char *const argv[] = { view, (char *)"serve", side_hook, NULL };
        execv(view, argv);
    }
    fprintf(stderr, "service: this package has no second scanner, it stays off\n");
}
#endif
