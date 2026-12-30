/*
 * dji_keep.h: where run/radio/dji lies. It is written every 2 s (sdk/tg_dji.h), 43,000 times a day: never on flash.
 *
 * run/ is in memory (tgd's runram.c). Where that was refused it is a folder on flash. Then the file lies in /tmp, and run/radio/dji is a
 * link to it, made once a start. So it is one file either way: what is said and its time cannot come apart, and nobody who reads it
 * needs to know. /tmp is empty after power-off: the link leads nowhere then, which is a missing file to all of them.
 *
 * Without memory in /tmp either, it is written on flash when something changes, and not again for the time: 10 s later it is an old word,
 * which may warn and not clear.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_DJI_KEEP_H
#define HOME_DJI_KEEP_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/vfs.h>
#include <unistd.h>

#include "radio_obey.h"

#ifndef DJI_DIR_RAM
#define DJI_DIR_RAM "/tmp"          /* TG_PATH_RAM_TMP */
#endif
#define DJI_DIR     RADIO_ROOT "/run/radio"
#define FILE_DJI    DJI_DIR "/dji"
#define FILE_RAM    DJI_DIR_RAM "/tinkerglass-dji"
#define DJI_TMPFS   0x01021994u     /* linux/magic.h */

enum { DJI_IN_RUN, DJI_IN_RAM, DJI_ON_FLASH };

static inline int dji_is_memory(const char *dir) {
    struct statfs s;
    return statfs(dir, &s) == 0 && (uint32_t)s.f_type == DJI_TMPFS;
}

static inline int dji_place(void) {
    if (dji_is_memory(DJI_DIR)) return DJI_IN_RUN;
    return dji_is_memory(DJI_DIR_RAM) ? DJI_IN_RAM : DJI_ON_FLASH;
}

/* run/radio/dji leads to the file in memory. Written only when it does not yet */
static inline int dji_lead(const char *to, const char *at) {
    char is[300], tmp[300];
    const ssize_t n = readlink(at, is, sizeof is);
    if (n == (ssize_t)strlen(to) && !memcmp(is, to, (size_t)n)) return 0;
    if (snprintf(tmp, sizeof tmp, "%s.tmp", at) >= (int)sizeof tmp) return -1;
    (void)unlink(tmp);
    if (symlink(to, tmp) == 0 && rename(tmp, at) == 0) return 0;
    (void)unlink(tmp);
    return -1;
}

/* changed: more than the time. 0: readers find it, or it stays as it was on purpose */
static inline int dji_keep(int place, const char *text, int changed) {
    if (place == DJI_IN_RAM) return radio_text_store(FILE_RAM, text) || dji_lead(FILE_RAM, FILE_DJI) ? -1 : 0;
    return place == DJI_IN_RUN || changed ? radio_text_store(FILE_DJI, text) : 0;
}

static inline int64_t dji_said_at(const char *path, char *text, size_t cap, const char *boot) {
    char v[64];
    if (radio_read(path, text, cap) <= 0 || !radio_field(text, "boot", v, sizeof v) || strcmp(v, boot)) return -1;
    return radio_field(text, "at", v, sizeof v) ? strtoll(v, NULL, 10) : 0;
}

/* The last that was said since power-on. Mostly it is one file. Two of them: run/ went from flash into memory meanwhile, which leaves the link
 * behind, or there was no room on flash for the link. 1: there is some */
static inline int dji_kept(char *text, size_t cap, const char *boot) {
    const int64_t ram = dji_said_at(FILE_RAM, text, cap, boot), run = dji_said_at(FILE_DJI, text, cap, boot);
    return ram > run ? dji_said_at(FILE_RAM, text, cap, boot) >= 0 : run >= 0;
}

#endif
