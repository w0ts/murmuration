// SPDX-License-Identifier: AGPL-3.0-or-later
/*
 * The picture's program may be started while the radio still loads (settings.h, early_start). Until it hears "go" it only does
 * what nobody else can notice: its libraries, its tables, its memory. No radio, no plane, no lease, no file, no sign of life.
 * "Go" is one byte in a pipe, given once the radio runs our firmware. A pipe that closes without it says: not this time. The
 * service holds the only other end, so that is also how a service that died says it.
 */
#ifndef TG_ANALOG_READY_H
#define TG_ANALOG_READY_H
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <unistd.h>

#define READY_LOOK_MS 100               /* a signal between the look at `quit` and the wait is seen this late at most */

/* In the child, before exec: this end goes with it (the other one closes there by itself) */
static inline int ready_keep(int fd) { return fcntl(fd, F_SETFD, 0); }

/* The picture's program. 1: go; 0: end now, nothing has been touched */
static inline int ready_wait(int fd, const volatile int *quit) {
    char c;
    while (!*quit) {
        struct pollfd p = { .fd = fd, .events = POLLIN };
        const int r = poll(&p, 1, READY_LOOK_MS);
        if (r < 0 && errno != EINTR) return 0;
        if (r > 0) return read(fd, &c, 1) == 1 && !*quit;
    }
    return 0;
}

/* The service. 0, or -1: nobody is there any more (SIGPIPE is ignored, view.c) */
static inline int ready_go(int fd) {
    ssize_t n;
    while ((n = write(fd, "g", 1)) < 0 && errno == EINTR) { }
    return n == 1 ? 0 : -1;
}
#endif
