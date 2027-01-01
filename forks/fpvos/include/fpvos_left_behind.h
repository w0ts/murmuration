/* fpvos_left_behind.h: what a session that was killed, or a battery that came off, leaves behind.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_LEFT_BEHIND_H
#define FPVOS_LEFT_BEHIND_H

#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

/* The note that our firmware is on the radio: 1: of this start of the goggles, 0: of an earlier one, or empty, for the battery came off before it
 * was on flash. -1: there is none, or it cannot be read now */
static inline int fpvos_note_holds(const char *path, const char *boot) {
    char mark[64];
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t n = read(fd, mark, sizeof mark - 1u);
    close(fd);
    if (n < 0) return -1;
    mark[n] = 0;
    return n && !strcmp(mark, boot);
}

/* No room for a new one: the note of a receiver that was killed says the same. It gets a new time, by which the preload sees that its tries begin
 * anew (guard.c). 0: it holds. Else errno stays: why there is no new one */
static inline int fpvos_note_again(const char *path, const char *boot) {
    const int why = errno;
    if (fpvos_note_holds(path, boot) == 1 && utimensat(AT_FDCWD, path, NULL, 0) == 0) return 0;
    errno = why;
    return -1;
}

/* DJI's firmware is back on the radio, and ours may follow: the note goes aside under this name, where nobody reads that ours is on, and its room stays
 * ours. A new note that finds none takes it back */
#define FPVOS_RADIO_ROOM_FILE "radio.room"

/* This start of the goggles, as those notes have it. 0: read */
static inline int fpvos_boot_read(char *out, size_t cap) {
    const int fd = open("/proc/sys/kernel/random/boot_id", O_RDONLY | O_CLOEXEC);
    const ssize_t n = fd < 0 ? -1 : read(fd, out, cap - 1u);
    if (fd >= 0) close(fd);
    out[n > 0 ? n : 0] = 0;
    return n > 0 ? 0 : -1;
}

/* When an air unit was last linked that was not known to be disarmed (fpvos_pair_may()), in microseconds since the goggles' start: the next receiver
 * is to know it too. Written again every so often while that is so */
#define FPVOS_MAY_FLY_EVERY_US 5000000u
static inline int fpvos_may_fly_note(const char *path, const char *boot, uint64_t us) {
    char next[340];
    if (snprintf(next, sizeof next, "%s.new", path) >= (int)sizeof next) return -1;
    FILE *f = fopen(next, "we");
    if (!f) return -1;
    const int put = fprintf(f, "%s%llu\n", boot, (unsigned long long)us) > 0;
    if (fclose(f) == 0 && put && rename(next, path) == 0) return 0;
    (void)unlink(next);
    return -1;
}
/* No room for it: an empty one needs none, and says that nobody knows */
static inline int fpvos_may_fly_unknown(const char *path) {
    const int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    return fd >= 0 && close(fd) == 0 ? 0 : -1;
}
/* 0: never: there is none, or it is whole and of another start. One that is damaged or cannot be read: as if it were now, and that is
 * noted, or it would be "now" for ever. It may have been that much later than it was written */
static inline uint64_t fpvos_may_fly_noted(const char *path, const char *boot, uint64_t now) {
    char is[64] = "";
    unsigned long long us = 0u;
    char end = 0;
    FILE *f = fopen(path, "re");
    if (!f && errno == ENOENT) return 0u;
    const int whole = f && fgets(is, sizeof is, f) && strchr(is, '\n') && fscanf(f, "%llu%c", &us, &end) == 2 && end == '\n' && us && fgetc(f) == EOF;
    if (f) (void)fclose(f);
    if (!whole) {
        if (*boot) (void)fpvos_may_fly_note(path, boot, now);
        return now;
    }
    if (strcmp(is, boot) != 0) return 0u;
    return now < FPVOS_MAY_FLY_EVERY_US || us > now - FPVOS_MAY_FLY_EVERY_US ? now : us + FPVOS_MAY_FLY_EVERY_US;
}

/* In the receiver's handler of SIGTERM. If its session was killed there is nobody to end one that hangs, and it holds the lock too: DJI's radio firmware
 * would not come back before a restart. So it ends itself, later than a session would have done it (STOP_MS). seconds 0: not a session's receiver */
#define FPVOS_END_BY_S 60u
static inline void fpvos_end_by(unsigned seconds) {
    static volatile sig_atomic_t told;
    if (!seconds || told) return;
    told = 1;
    (void)signal(SIGALRM, SIG_DFL);
    (void)alarm(seconds);
}

#endif
