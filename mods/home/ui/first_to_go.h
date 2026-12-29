/*
 * first_to_go.h: what plays or makes a recording ends first when the goggles run out of memory: always, not only while
 * the order in tg_oom.h is switched on, and with a low score: see FIRST in rust/ui/src/child.rs. For home_player, and in Home between fork and exec, so
 * that HDZero's program (forks/open_ofdm, view/play_home.h) has the same place. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_FIRST_TO_GO_H
#define HOME_FIRST_TO_GO_H

#include "tg_oom.h"

#ifdef TG_HOST
#define OOM_FILE getenv("HOME_OOM")
#else
#define OOM_FILE "/proc/self/oom_score_adj"
#endif

enum { FIRST_TO_GO = 1 /* above DJI's (at most 0), and below 6 and 12, where the kernel ends programs while much is free */ };

/* Only higher: whoever started it may have more already */
static inline void first_to_go(void) {
    char t[16];
    const char *path = OOM_FILE;
    const int fd = path ? open(path, O_RDWR | O_CLOEXEC) : -1;
    if (fd < 0) return;                     /* not on Linux */
    const ssize_t k = read(fd, t, sizeof t - 1);
    t[k > 0 ? k : 0] = 0;
    if (k > 0 && atoi(t) < FIRST_TO_GO) {
        const int n = snprintf(t, sizeof t, "%d\n", FIRST_TO_GO);
        if (pwrite(fd, t, (size_t)n, 0) != n) perror("oom_score_adj");
    }
    close(fd);
}

#endif
