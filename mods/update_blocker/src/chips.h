/*
 * chips.h: does the updater check or update one of the goggles' other chips? Its status stays idle meanwhile; only its log says so.
 * DJI's logcat writes /blackbox/system/upgrade.log as it goes (seen on the Goggles 3, 01.00.1600), and in it
 * "compatible status change from 255 -> 3", "3 -> 4", "4 -> 255": 255 is at rest. No update of a chip was ever seen there, so anything
 * but 255 counts as busy. Without the log only the updater's status counts. Tests: test/chips_test.c.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef UPDATE_BLOCK_CHIPS_H
#define UPDATE_BLOCK_CHIPS_H

#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define UB_LOG "/blackbox/system/upgrade.log"
#define UB_LOG_TAIL (8 << 20)   /* read of it at first: all, as logcat begins a new one at 4 MB. An update of a chip may write much */
#define UB_LOG_S 300        /* nothing new for so long: nobody writes it any more. In use there is a line every 12 s */
#define UB_AT_REST 255

typedef struct {
    int fd, busy;
    long grown;             /* when it last had something new */
    size_t length;
    char line[256];
} ub_chips;

static inline void ub_chips_init(ub_chips *c) { *c = (ub_chips){ .fd = -1 }; }

/* The log is not kept open once the updater is stopped */
static inline void ub_chips_close(ub_chips *c) {
    if (c->fd >= 0) close(c->fd);
    ub_chips_init(c);
}

static inline void ub_chips_line(ub_chips *c) {
    static const char said[] = "compatible status change from ";
    c->line[c->length] = 0;
    c->length = 0;
    const char *at = strstr(c->line, said), *to = at ? strstr(at, "-> ") : NULL;
    if (to) c->busy = atoi(to + 3) != UB_AT_REST;
    else if (strstr(c->line, "[New AP Boot]")) c->busy = 0;
}

static inline void ub_chips_read(ub_chips *c, long now) {
    char part[4096];
    for (ssize_t n; (n = read(c->fd, part, sizeof part)) > 0;) {
        c->grown = now;
        for (ssize_t i = 0; i < n; i++) {
            /* zero bytes, left by a power cut, end a line too */
            if (part[i] == '\n' || !part[i]) {
                if (c->length) ub_chips_line(c);
            }
            else if (c->length < sizeof c->line - 1) c->line[c->length++] = part[i];
        }
    }
}

static inline int ub_chips_busy(ub_chips *c, const char *path, long now) {
    struct stat ours, there;
    if (c->fd < 0) {
        c->fd = open(path, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
        if (c->fd < 0) return 0;
        c->grown = now;
        if (fstat(c->fd, &ours) == 0 && ours.st_size > UB_LOG_TAIL) lseek(c->fd, -UB_LOG_TAIL, SEEK_END);
    }
    ub_chips_read(c, now);
    if (fstat(c->fd, &ours) == 0 && ours.st_size < lseek(c->fd, 0, SEEK_CUR)) {      /* it was emptied */
        lseek(c->fd, 0, SEEK_SET);
        c->length = 0;
        ub_chips_read(c, now);
    }
    /* logcat begins a new one at 4 MB; the end of the old one is read above */
    if (stat(path, &there) == 0 && fstat(c->fd, &ours) == 0 && (there.st_ino != ours.st_ino || there.st_dev != ours.st_dev)) {
        const int fd = open(path, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
        if (fd >= 0) {
            ub_chips_read(c, now);
            close(c->fd);
            c->fd = fd;
            c->length = 0;
            ub_chips_read(c, now);
        }
    }
    return c->busy && now - c->grown < UB_LOG_S;
}

/* After ub_chips_busy: is it to be said whether the log could be opened? *said: what was said last, -1 at first */
static inline int ub_chips_news(const ub_chips *c, int *said) {
    const int opened = c->fd >= 0, news = opened != *said;
    *said = opened;
    return news;
}

#endif
