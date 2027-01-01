/*
 * recorder_lock.h: fpvOS as its authors make it does not know recorder.h. Its session has the lock of run/fpvos/view.lock, and leaves the
 * recorder alone while Home says so in run/fpvos/front (rust/home/src/fpvos): here its picture is said for it. "look" at the beginning of
 * the file: whoever has the lock only listens, and there is no picture. Part of recorder.c, which includes it once.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_RECORDER_LOCK_H
#define HOME_RECORDER_LOCK_H

#include <errno.h>
#include <fcntl.h>
#include <sys/file.h>
#include <unistd.h>

#define FPVOS_LOCK RADIO_ROOT "/run/fpvos/view.lock"
#define FPVOS_SLOWEST_US 11800          /* its panel goes down to 85 Hz */

static int fpvos_has_a_session(void) {
    char who[4];
    const int fd = open(FPVOS_LOCK, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0 && errno == EWOULDBLOCK;
    const int looks = held && pread(fd, who, sizeof who, 0) == (ssize_t)sizeof who && !memcmp(who, "look", sizeof who);
    close(fd);
    return held && !looks;
}

/* Each round. Its end is said once: after that another receiver's picture counts */
static void fpvos_says(int (*picture_is)(const recorder_picture *)) {
    static int was;
    const recorder_picture p = { .me = "fpvos", .on = fpvos_has_a_session(), .slowest_us = FPVOS_SLOWEST_US };
    if (p.on || was) (void)picture_is(&p);
    was = p.on;
}

#endif
