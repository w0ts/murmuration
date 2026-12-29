/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * osd_say.h: the letters that the flight controller writes on the screen, for the home screen: it makes a recording's subtitles of them.
 * The same file in each receiver that gets them as letters.
 *
 *   run/radio/osd   source=<receiver> at=<ms, CLOCK_MONOTONIC> cols=<n> rows=<n> fc=<BTFL, or nothing>\n
 *                   then cols * rows cells of two bytes, little-endian, row by row. Whole each time, once a second at most
 *
 * It is never logged, for there may be a position in it, and it goes when the receiver ends.
 * osd_say_keep() only copies, and never waits: it is for the receiving thread. osd_say_step() writes, on another one.
 */
#ifndef OSD_SAY_H
#define OSD_SAY_H

#include <fcntl.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#define OSD_SAY_FILE "run/radio/osd"
enum { OSD_SAY_COLS = 53, OSD_SAY_ROWS = 20, OSD_SAY_MS = 900 };

typedef struct {
    pthread_mutex_t mu;
    int64_t at, next;                   /* next: the receiving thread's */
    int cols, rows, fresh;
    char fc[5];
    uint16_t cell[OSD_SAY_ROWS * OSD_SAY_COLS];
} osd_say;
#define OSD_SAY_INIT { .mu = PTHREAD_MUTEX_INITIALIZER }

/* Is it time for another one? */
static inline int osd_say_due(const osd_say *s, int64_t now) { return now >= s->next; }

/* `cell`: rows of `stride` cells. fc: four letters, or 0 */
static inline void osd_say_keep(osd_say *s, const uint16_t *cell, int cols, int rows, int stride, uint32_t fc, int64_t now) {
    if (!osd_say_due(s, now) || cols < 1 || rows < 1 || cols > OSD_SAY_COLS || rows > OSD_SAY_ROWS || pthread_mutex_trylock(&s->mu)) return;
    s->next = now + OSD_SAY_MS;
    for (int r = 0; r < rows; r++) memcpy(s->cell + r * cols, cell + r * stride, sizeof *cell * (size_t)cols);
    for (int i = 0; i < 4; i++) s->fc[i] = (char)(fc >> 8 * i);
    s->cols = cols; s->rows = rows; s->at = now; s->fresh = 1;
    pthread_mutex_unlock(&s->mu);
}

/* 0: nothing new, or written; -1: it cannot be written */
static inline int osd_say_step(osd_say *s, const char *path, const char *me) {
    char tmp[300];
    uint8_t out[128 + sizeof s->cell];
    pthread_mutex_lock(&s->mu);
    const int fresh = s->fresh;
    int n = 0;
    if (fresh) {
        n = snprintf((char *)out, 128, "source=%s at=%lld cols=%d rows=%d fc=%s\n", me, (long long)s->at, s->cols, s->rows, s->fc);
        memcpy(out + n, s->cell, sizeof *s->cell * (size_t)(s->cols * s->rows));
        n += (int)sizeof *s->cell * s->cols * s->rows;
        s->fresh = 0;
    }
    pthread_mutex_unlock(&s->mu);
    if (!fresh) return 0;
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return -1;
    const int whole = write(fd, out, (size_t)n) == n;
    if ((close(fd) == 0) & whole && rename(tmp, path) == 0) return 0;
    (void)unlink(tmp);
    return -1;
}

static inline void osd_say_clear(const char *path) { (void)unlink(path); }

#endif
