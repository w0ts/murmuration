/*
 * fpvos_analog.h — whether the Analog mod has the radio, and asking it to give it back.
 *
 * From OpenOFDM (src/analog.h and switch_from_analog() in src/channels.c, by j4sper).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_ANALOG_H
#define FPVOS_ANALOG_H

#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <sys/file.h>
#include <unistd.h>

#include "tg_fpvos_contract.h"

/* Analog's note of the boot in which it took the radio. It stays when Analog dies or cannot load DJI's firmware again, for
 * its next service to do that; one from an earlier boot means nothing. */
static inline int fpvos_analog_marked(int dir) {
    char mark[64], boot[64];
    int fd = openat(dir, TG_FPVOS_ANALOG_RADIO, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno == ENOENT ? 0 : -1;
    const ssize_t n = read(fd, mark, sizeof mark);
    close(fd);
    if (n <= 0) return -1;
    fd = open(TG_FPVOS_BOOT_ID, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t k = read(fd, boot, sizeof boot);
    close(fd);
    return n == k ? !memcmp(mark, boot, (size_t)n) : -1;
}

/* 0: the radio is not Analog's (or there is no Analog), 1: it is, or is still to be given back, -1: cannot tell.
 * Analog holds its lock until DJI's firmware runs again. */
static inline int fpvos_analog_state(const char *dir) {
    const int d = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (d < 0) return errno == ENOENT ? 0 : -1;
    const int fd = openat(d, TG_FPVOS_ANALOG_LOCK, O_RDONLY | O_CLOEXEC);
    int state = 0;
    if (fd < 0) state = errno == ENOENT ? 0 : -1;
    else if (flock(fd, LOCK_SH | LOCK_NB) != 0) state = errno == EWOULDBLOCK ? 1 : -1;
    if (!state) state = fpvos_analog_marked(d);
    if (fd >= 0) close(fd);
    close(d);
    return state;
}

/* What Analog's own row in Select Aircraft writes when another aircraft is chosen: Analog ends its session itself. 0, or -1 */
static inline int fpvos_analog_leave(const char *dir) {
    const int d = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (d < 0) return -1;
    const int fd = openat(d, TG_FPVOS_ANALOG_LEAVE, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    const int ok = fd >= 0 && write(fd, "1\n", 2) == 2;
    if (fd >= 0) close(fd);
    close(d);
    return ok ? 0 : -1;
}

#endif
