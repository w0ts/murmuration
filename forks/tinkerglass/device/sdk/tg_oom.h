/*
 * tg_oom.h — who ends first when the goggles run out of memory: ours before DJI's.
 *
 * The kernel ends the program with the highest score, and a child begins with its parent's. So a program of ours raises
 * its own score first thing after its start, or in the child between fork and exec. It only ever raises it, and one
 * that cannot goes on as it is.
 *
 * Off unless the file TG_OOM_SWITCH exists: the scores DJI's programs have on the goggles must be known first
 * (docs/safety.md, "Out of memory"). It counts for programs that start from then on.
 *
 * Never in tgd, dji_glasses (nor a hook inside it), core.link, or a program that gives the radio or the screen back to DJI:
 *  - what they start would begin with the raised score, and core.link starts tgd, which starts DJI's UI;
 *  - a program that becomes another one with exec takes its score along. A page that becomes a receiver is
 *    TG_OOM_RECEIVER, not TG_OOM_PAGE.
 *
 * Header-only. The same numbers for the services: os/core/src/memory.rs. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_OOM_H
#define TG_OOM_H

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "tg_contract.h"

#define TG_OOM_SWITCH TG_PATH_CONFIG "/memory_order"

enum {
    TG_OOM_PAGE     = 1000,     /* settings, bars, recordings, small pictures */
    TG_OOM_SERVICE  = 900,
    TG_OOM_HOME     = 800,
    TG_OOM_CORE     = 600,      /* the hub, and the core that runs the services */
    TG_OOM_RECEIVER = 300       /* the flight picture: the last of ours */
};

static inline int tg_oom_on(void) {
    char p[512];
    const char *root = NULL;
#ifdef TG_HOST
    root = getenv("TG_ROOT");
#endif
    snprintf(p, sizeof p, "%s%s", root ? root : "", TG_OOM_SWITCH);
    return access(p, F_OK) == 0;
}

/* 0, also when it is off or the score is that high already; else -errno. Safe between fork and exec. */
static inline int tg_oom_set(int score) {
    if (!tg_oom_on()) return 0;
    char t[16];
    const int fd = open("/proc/self/oom_score_adj", O_RDWR | O_CLOEXEC);
    if (fd < 0) return -errno;
    const ssize_t k = read(fd, t, sizeof t - 1);
    int rc = k < 0 ? -errno : 0;
    if (k >= 0) {
        t[k] = 0;
        if (k == 0) rc = -EIO;
        else if (atoi(t) < score) {
            const int n = snprintf(t, sizeof t, "%d", score);
            const ssize_t w = pwrite(fd, t, (size_t)n, 0);
            if (w != n) rc = w < 0 ? -errno : -EIO;
        }
    }
    close(fd);
    return rc;
}

/* The same, and says it on stderr when it cannot */
static inline void tg_oom_raise(int score) {
    const int rc = tg_oom_set(score);
    if (rc < 0) dprintf(STDERR_FILENO, "out of memory, order: score %d not set: %s\n", score, strerror(-rc));
}

#endif
