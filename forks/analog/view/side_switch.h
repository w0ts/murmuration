/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_switch.h: which of the two builds of this program runs. Both come from the same sources: `analog_view` as delivered, and
 * `analog_view_side` with the scanners of side.h in it, which needs the radio's two images built with them.
 *
 * The service is started as analog_view, always. Only when Analog's settings ask for a scanner (scan_beside=1, scan_direct=1 or 2; both
 * hidden, both off) and all three files are there does it become the other one, before it has touched anything. So with the switch off
 * not one byte of the scanners runs, on the goggles or in the radio. A radio left with the other build's images answers its ping with
 * another number (IQP_PROTO) and is loaded anew.
 */
#ifndef TG_ANALOG_SIDE_SWITCH_H
#define TG_ANALOG_SIDE_SWITCH_H
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#define SIDE_HOOK    "radio_hook_side.bin"
#define SIDE_CP_HOOK "cp_hook_side.bin"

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

/* Comes back only when the other program cannot be started: then this one goes on, without a scanner */
static inline void side_become(const char *hook)
{
    char self[300], view[320], side_hook[320];
    const ssize_t k = readlink("/proc/self/exe", self, sizeof self - 1);
    self[k > 0 ? k : 0] = 0;
    if (side_files(self, hook, view, side_hook, sizeof view) == 0) {
        char *const argv[] = { view, (char *)"serve", side_hook, NULL };
        execv(view, argv);
    }
    fprintf(stderr, "service: this package has no second scanner, it stays off\n");
}
#endif
