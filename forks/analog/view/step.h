// SPDX-License-Identifier: AGPL-3.0-or-later
/*
 * What the service is doing, and since when: one line of a fixed length in service.step, in RAM (now_dir.h). The service writes it
 * once a second while it watches the picture, and at each step of a load or a way back; entry.c reads it, for the log, and for how
 * long it waits before a service that hangs is ended (radio_unhang.h): one that is ended in the middle of a load leaves the radio in
 * its boot loader.
 */
#ifndef ANALOG_STEP_H
#define ANALOG_STEP_H
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include "../now_dir.h"

#ifndef STEP_FILE                       /* tests have their own */
#define STEP_FILE ANALOG_NOW_DIR "/service.step"
#endif
#define STEP_LEN   96
#define STEP_LONG_MS 60000              /* longer than any single step may take: the longest is 20 s (load.c) */

static inline int64_t step_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* Written in place, whole: a reader never finds half a line. What cannot be written is missing in the log, no more */
static inline void step_is(const char *what) {
    char line[STEP_LEN + 1];
    snprintf(line, sizeof line, "%lld %s", (long long)step_ms(), what);
    const size_t n = strlen(line);
    memset(line + n, ' ', STEP_LEN - n);
    line[STEP_LEN - 1] = '\n';
    const int fd = open(STEP_FILE, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return;
    (void)!pwrite(fd, line, STEP_LEN, 0);
    close(fd);
}

/* The same, and a line in service.log, which has the time in front of it: how long each step takes */
static inline void step_say(const char *what) {
    step_is(what);
    fprintf(stderr, "step: %s\n", what);
}

/* The stopwatch of a start: "start: <step> +<ms> ms", the same line in all receivers. From the command on, over the change to the
 * picture's program, until the first picture; without a start it says nothing */
#define START_ENV "ANALOG_START"
static inline void start_begin(void) {
    char at[24];
    snprintf(at, sizeof at, "%lld", (long long)step_ms());
    setenv(START_ENV, at, 1);
}
static inline void start_over(void) { unsetenv(START_ENV); }
static inline void start_say(const char *step) {
    const char *const at = getenv(START_ENV);
    if (at) fprintf(stderr, "start: %s +%lld ms\n", step, (long long)step_ms() - atoll(at));
}

/* How old the last sign is, in ms, and what it said; -1: there is none */
static inline int64_t step_age(char *what, size_t n) {
    char line[STEP_LEN + 1];
    long long at;
    int from = 0;
    const int fd = open(STEP_FILE, O_RDONLY | O_CLOEXEC);
    const ssize_t k = fd >= 0 ? pread(fd, line, STEP_LEN, 0) : -1;
    if (fd >= 0) close(fd);
    if (k != STEP_LEN) return -1;
    line[STEP_LEN] = 0;
    for (size_t i = STEP_LEN; i > 0 && (line[i - 1] == ' ' || line[i - 1] == '\n'); i--) line[i - 1] = 0;
    if (sscanf(line, "%lld %n", &at, &from) != 1 || !from) return -1;
    snprintf(what, n, "%s", line + from);
    return step_ms() - at;
}
#endif
