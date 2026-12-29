/*
 * first_to_go.h: what plays or makes a recording ends first when the goggles run out of memory: as every page in
 * tg_oom.h, but always, not only while that order is switched on. For home_player, and in Home between fork and exec, so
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

/* Only higher: the settings may have it already */
static inline void first_to_go(void) {
    char t[16];
    const char *path = OOM_FILE;
    const int fd = path ? open(path, O_RDWR | O_CLOEXEC) : -1;
    if (fd < 0) return;                     /* not on Linux */
    const ssize_t k = read(fd, t, sizeof t - 1);
    t[k > 0 ? k : 0] = 0;
    if (k > 0 && atoi(t) < TG_OOM_PAGE) {
        const int n = snprintf(t, sizeof t, "%d", TG_OOM_PAGE);
        if (pwrite(fd, t, (size_t)n, 0) != n) perror("oom_score_adj");
    }
    close(fd);
}

#endif
