// SPDX-License-Identifier: AGPL-3.0-or-later
/*
 * The picture's sign of life for the service: a counter in the kernel (eventfd) that the picture inherits. It needs no
 * storage: the status file grows old when /data is full or slow, and a good picture was killed for that. Nor the wall clock:
 * the service notes its own time when it finds a sign. The picture gives it from the loop that shows the picture, never from
 * a thread or a timer of its own: one that hangs must fall silent.
 */
#ifndef TG_ANALOG_ALIVE_H
#define TG_ANALOG_ALIVE_H
#include <fcntl.h>
#include <stdint.h>
#include <sys/eventfd.h>
#include <unistd.h>

/* The service's; -1: none to be had */
static inline int alive_new(void) { return eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC); }
/* In the child, before exec: this one goes with it */
static inline int alive_keep(int fd) { return fcntl(fd, F_SETFD, 0); }
/* Never waits, and nobody has to read it */
static inline void alive_sign(int fd) {
    const uint64_t one = 1;
    if (fd >= 0) (void)!write(fd, &one, sizeof one);
}
/* Was there a sign since the last look? */
static inline int alive_seen(int fd) {
    uint64_t n = 0;
    return fd >= 0 && read(fd, &n, sizeof n) == (ssize_t)sizeof n && n > 0;
}
#endif
