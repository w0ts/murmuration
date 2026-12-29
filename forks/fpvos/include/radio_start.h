/*
 * radio_start.h — a receiver's start: a stopwatch, and the switches of its quick steps. The same file in every receiver.
 *
 *   start: loaded +1830 ms (08:37:01.700Z)      one line per step; +: since the first step of this start
 *
 * run/radio/slow_start names the steps that are done the old way, or says "all"; no file: all quick.
 *   console    the boot loader's answer ends with its prompt (console.h); old: 20 ms of silence after it
 *   poll       looking every 10 ms for what the radio does next; old: every 20 or 50 ms
 *   reset      a short reset pulse when the radio's power was on; old: always 120 ms
 *   scan       from the scan straight to the channel; old: DJI's firmware is loaded in between
 * A start that fails is tried again the old way (radio_slow_now, RADIO_SLOW_ENV). Nothing here is about whether the radio may be taken, about
 * waiting for DJI's service to stop, or about the read-back checks: those are the same both ways.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_START_H
#define RADIO_START_H

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#ifndef RADIO_SLOW_FILE
#ifdef RADIO_ROOT                               /* tests have their own (radio_obey.h) */
#define RADIO_SLOW_FILE RADIO_ROOT "/run/radio/slow_start"
#else
#define RADIO_SLOW_FILE "/data/tinkerglass/run/radio/slow_start"
#endif
#endif
#define RADIO_START_ENV "TG_RADIO_START_MS"     /* goes along to the next program of the same start */
#define RADIO_SLOW_ENV  "TG_RADIO_SLOW"         /* the same: that program does everything the old way */

/* 1: this try is done the old way throughout */
static inline int *radio_slow_flag(void) { static int slow; return &slow; }
static inline void radio_slow_now(int slow) { *radio_slow_flag() = slow; }

/* Whole words, any white space between them */
static inline int radio_word_in(const char *text, const char *word) {
    const size_t k = strlen(word);
    for (const char *p = text; *p;) {
        p += strspn(p, " \t\r\n,");
        const size_t n = strcspn(p, " \t\r\n,");
        if (n == k && !strncmp(p, word, n)) return 1;
        p += n;
    }
    return 0;
}

/* 1: this step the quick way */
static inline int radio_quick(const char *step) {
    char text[128];
    if (*radio_slow_flag() || getenv(RADIO_SLOW_ENV)) return 0;
    const int fd = open(RADIO_SLOW_FILE, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno == ENOENT;         /* there, and not readable: the old way */
    const ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    if (n < 0) return 0;
    text[n] = 0;
    return !radio_word_in(text, "all") && !radio_word_in(text, step);
}

static inline int64_t radio_clock_ms(clockid_t c) {
    struct timespec t;
    clock_gettime(c, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* When this start began, on the monotonic clock; 0: not yet */
static inline int64_t *radio_start_at(void) { static int64_t at; return &at; }

/* The start begins now: something was chosen */
static inline void radio_start_begin(void) { *radio_start_at() = radio_clock_ms(CLOCK_MONOTONIC); }

/* Before the next program of the same start takes over (exec, fork): it counts on from here. While no other thread runs */
static inline void radio_start_hand_on(void) {
    char v[32];
    if (!*radio_start_at()) return;
    snprintf(v, sizeof v, "%lld", (long long)*radio_start_at());
    (void)setenv(RADIO_START_ENV, v, 1);
}

static inline void radio_start_mark(const char *step) {
    int64_t *const from = radio_start_at();
    const char *const v = *from ? NULL : getenv(RADIO_START_ENV);
    if (v) *from = atoll(v);
    if (!*from) radio_start_begin();
    const int64_t wall = radio_clock_ms(CLOCK_REALTIME);
    const time_t s = (time_t)(wall / 1000);
    struct tm tm;
    char at[16] = "";
    if (gmtime_r(&s, &tm)) (void)strftime(at, sizeof at, "%H:%M:%S", &tm);
    fprintf(stderr, "start: %s +%lld ms (%s.%03dZ)%s\n", step, (long long)(radio_clock_ms(CLOCK_MONOTONIC) - *from),
            at, (int)(wall % 1000), *radio_slow_flag() || getenv(RADIO_SLOW_ENV) ? ", the old way" : "");
}

#endif /* RADIO_START_H */
