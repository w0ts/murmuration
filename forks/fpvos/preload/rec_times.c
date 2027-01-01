/*
 * rec_times.c — DJI's files of a session's recordings get the time they really took.
 *
 * DJI's recorder takes every second refresh of the panel: 50 a second at its 100 Hz, 45 when it follows a camera of 90. The
 * muxer does not write when a frame came. It puts each on a grid, by its gap to the one before, and the grid is 48, 50 or 60
 * a second, by the last O4 stream. A late frame counts a slot more and the one after it, which cannot count less than one,
 * does not make up for it; on a grid that does not fit the panel all are off. So a file plays too slow or too fast, by some
 * percent up to a fifth, and unevenly.
 *
 * The number of frames is right, and how long it took we know. So once DJI has closed the files, their frames are spread
 * evenly over that time, whatever the grid was. Where a file has a gap of three frames or more some really are missing,
 * and it keeps the gap. The recorder's rate, which an O4 recording would find changed, is let be.
 *
 * It takes a thread, which is there only while a recording of ours is not done with: the card can be slow. Nothing is
 * written while anything records. A file is ours if its number comes after all there were when we began and before those of
 * our next one, and it was made meanwhile.
 *
 * After OpenOFDM (rec_times.c), which has it from the Analog mod (record.c, MacieGx and others).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dirent.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "movtime.h"
#include "rec_times.h"
#include "tg_fpvos_contract.h"

enum { IDLE = 1, STARTING, RECORDING, STOPPING }; /* media_rec_record_status_e */
#define ROUND_MS   250
#define MS         1000000LL
#define MAC_EPOCH  2082844800LL /* 1904 to 1970 */
#define FILES_MAX  8  /* of one recording */
#define PENDING    8  /* recordings: link lost and found again */
#define NAME       64 /* "101MEDIA/DJI_0101.MOV" */

typedef struct {
    int64_t t0, t1;         /* CLOCK_MONOTONIC, ns; t1 0: it runs */
    int64_t real;           /* t0 by the clock the files are dated with */
    int     looked, seen;   /* `after` is known; it was RECORDING */
    char    after[NAME];    /* the newest file from before it */
} rec_t;

static const tg_host *H;
static int (*g_state)(void);
static const char *g_dcim = TG_RECORD_DCIM;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER; /* never held while a file is touched */
static struct { rec_t r[PENDING]; int n, runs; } Q;      /* only the thread takes one out */

static int64_t now_ns(clockid_t c) { struct timespec t; clock_gettime(c, &t); return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec; }

double rec_times_period(double wall, uint32_t frames, uint32_t holes, double hole_s, double *hole)
{
    const double slot = TG_RECORD_SLOT_US * 1e-6, rest = (double)frames - holes;
    *hole = 1;
    if (frames < TG_RECORD_FRAMES_MIN || rest < 1) return 0;
    double p = (wall - hole_s) / rest;
    if (p < slot) { /* they cannot come faster, so the holes are too long */
        p = slot;
        if (holes) *hole = (wall - rest * p) / hole_s;
        if (*hole * hole_s < holes * p) *hole = holes ? holes * p / hole_s : 1;
    }
    const double is = rest * p + *hole * hole_s;
    return p > TG_RECORD_SLOW_US * 1e-6 || is - wall > TG_RECORD_SLACK_MS * 1e-3 ? 0 : p;
}

static int is_movie(const char *dir, const char *f)
{
    const size_t l = strlen(f), a = strlen(TG_RECORD_PREFIX), z = strlen(TG_RECORD_SUFFIX);
    return dir[0] != '.' && strlen(dir) < 24 && l > a + z && l < 40 && !strncmp(f, TG_RECORD_PREFIX, a) && !strcmp(f + l - z, TG_RECORD_SUFFIX);
}

/* The newest movies up to `last` ("": all), newest first; by name, for DJI counts on, and the goggles' clock may go back at a
 * start. How many of `max`; -1: no card */
static int newest(char names[][NAME], int max, const char *last)
{
    int n = 0;
    DIR *top = opendir(g_dcim);
    if (!top) return -1;
    for (struct dirent *d; (d = readdir(top));) {
        char dir[300];
        snprintf(dir, sizeof dir, "%.200s/%.80s", g_dcim, d->d_name);
        DIR *sub = d->d_name[0] == '.' ? NULL : opendir(dir);
        for (struct dirent *e; sub && (e = readdir(sub));) {
            char name[NAME];
            if (!is_movie(d->d_name, e->d_name)) continue;
            snprintf(name, sizeof name, "%.23s/%.39s", d->d_name, e->d_name);
            if (last[0] && strcmp(name, last) > 0) continue;
            int i = n < max ? n++ : max;
            for (; i > 0 && strcmp(names[i - 1], name) < 0; i--) if (i < max) memcpy(names[i], names[i - 1], NAME);
            if (i < max) memcpy(names[i], name, NAME);
        }
        if (sub) closedir(sub);
    }
    closedir(top);
    return n;
}

static int open_movie(const char *name, int flags)
{
    char path[300];
    snprintf(path, sizeof path, "%s/%s", g_dcim, name);
    return open(path, flags | O_CLOEXEC);
}

static int read_movie(const char *name, movtime_t *m)
{
    const int fd = open_movie(name, O_RDONLY), r = fd < 0 ? -1 : movtime_read(fd, m);
    if (fd >= 0) close(fd);
    return r;
}

/* The newest file that is finished: the one a recording has just begun is not, and does not count */
static int look(char after[NAME])
{
    char names[FILES_MAX][NAME];
    movtime_t m;
    after[0] = 0;
    const int n = newest(names, FILES_MAX, "");
    for (int i = 0; i < n; i++) if (read_movie(names[i], &m) == 0) { memcpy(after, names[i], NAME); break; }
    return n;
}

/* The files of `r`, none of them later than `last` ("": it is the last one). 1: done with them, corrected or left as they are;
 * 0: not yet readable */
static int correct(const rec_t *r, const char *last)
{
    char names[FILES_MAX + 1][NAME];
    movtime_t m[FILES_MAX + 1];
    const int have = newest(names, FILES_MAX + 1, last);
    const double start = (double)r->real * 1e-9, stop = start + (double)(r->t1 - r->t0) * 1e-9;
    double first = start, hole_s = 0, hole;
    uint32_t frames = 0, holes = 0;
    int n = 0;
    for (; n < have && strcmp(names[n], r->after) > 0; n++) {
        if (read_movie(names[n], &m[n])) {
            if (!n) return 0;
            break; /* DJI closes one file before it begins the next: this is an old one, torn */
        }
        const double made = (double)((int64_t)m[n].created - MAC_EPOCH);
        if (made < start - 1.5 || made > stop + 1.5) {
            TG_LOG(H, TG_INFO, "recording: %s was not made meanwhile: times left as they are", names[n]);
            return 1;
        }
        frames += m[n].frames;
        holes += m[n].holes;
        hole_s += m[n].hole_s;
        first = made + TG_RECORD_FIRST_MS * 1e-3; /* the last one is the oldest */
    }
    if (n < 1) return last[0] != 0;
    const double wall = stop - (first > start ? first : start), p = n > FILES_MAX ? 0 : rec_times_period(wall, frames, holes, hole_s, &hole);
    if (!(p > 0)) {
        TG_LOG(H, TG_INFO, "recording: %s and %d more, %u frames in %.1f s: times left as they are", names[0], n - 1, frames, wall);
        return 1;
    }
    while (n-- > 0) {
        movtime_t is;
        const int fd = open_movie(names[n], O_RDWR), e = fd < 0 ? -1 : movtime_retime(fd, p, hole, &is);
        if (fd >= 0) close(fd);
        if (e) TG_LOG(H, TG_WARN, "recording: %s not corrected (%d)%s", names[n], e, e == -3 ? ": some of its times are new" : "");
        else TG_LOG(H, TG_INFO, "recording: %s, %u frames: %.2f s, was %.2f (%.2f ms a frame, was a grid of %.2f; %u gaps, %.2f s)",
                    names[n], is.frames, is.seconds, m[n].seconds, p * 1e3, m[n].grid * 1e3, m[n].holes, m[n].hole_s);
    }
    return 1;
}

static void take_out(int i) /* under g_mu */
{
    memmove(&Q.r[i], &Q.r[i + 1], (size_t)(Q.n - i - 1) * sizeof Q.r[0]);
    Q.n--;
}

static int64_t g_idle; /* the thread's: since when nothing records, 0: something does */

/* 0: nothing is left to do, and the thread is to end */
static int round_step(void)
{
    char after[NAME] = "", last[NAME] = "";
    pthread_mutex_lock(&g_mu);
    const int n = Q.n;
    int k = 0;
    while (k < n && Q.r[k].looked) k++;
    pthread_mutex_unlock(&g_mu);
    const int s = g_state(); /* after that: it tells of the last one, unless another begins by now */
    const int64_t t = now_ns(CLOCK_MONOTONIC);
    g_idle = s != IDLE ? 0 : g_idle ? g_idle : t;
    if (k < n && look(after) < 0) k = n; /* no card: again next round */

    pthread_mutex_lock(&g_mu);
    for (; k < n; k++) { memcpy(Q.r[k].after, after, NAME); Q.r[k].looked = 1; }
    rec_t *now = Q.n && Q.n == n ? &Q.r[n - 1] : NULL;
    if (now && s == RECORDING) now->seen = 1;
    if (now && s == IDLE && !now->t1) {
        if (now->seen) now->t1 = t - ROUND_MS / 2 * MS; /* DJI ended it: the card is full */
        else if (t - now->t0 > TG_RECORD_SETTLE_MS * MS) take_out(n - 1); /* it never began */
    }
    const rec_t r = Q.r[0];
    const int over = Q.n && r.t1 && g_idle && t - g_idle >= TG_RECORD_CLOSED_MS * MS;
    const int known = r.looked && (Q.n < 2 || Q.r[1].looked);
    if (Q.n > 1) memcpy(last, Q.r[1].after, NAME);
    pthread_mutex_unlock(&g_mu);

    int done = over && known && correct(&r, last);
    if (over && !done && t - g_idle > TG_RECORD_SETTLE_MS * MS) {
        TG_LOG(H, TG_WARN, "recording: no finished file of it: nothing to correct");
        done = 1;
    }
    pthread_mutex_lock(&g_mu);
    if (done) take_out(0);
    const int more = Q.n;
    if (!more) { Q.runs = 0; g_idle = 0; }
    pthread_mutex_unlock(&g_mu);
    return more;
}

#ifndef REC_TIMES_NO_THREAD
static void *times_thread(void *arg)
{
    (void)arg;
    while (round_step()) usleep(ROUND_MS * 1000);
    return NULL;
}
#endif

void rec_times_start(const tg_host *host, int (*state)(void)) { H = host; g_state = state; }

void rec_times_began(int64_t t0)
{
    if (!g_state) return;
    const int64_t real = now_ns(CLOCK_REALTIME) - (now_ns(CLOCK_MONOTONIC) - t0);
    pthread_mutex_lock(&g_mu);
    if (Q.n && !Q.r[Q.n - 1].t1) Q.r[Q.n - 1].t1 = t0; /* DJI ended that one, and we had not seen it yet */
    const int full = Q.n == PENDING;
    if (!full) Q.r[Q.n++] = (rec_t){ .t0 = t0, .real = real };
#ifndef REC_TIMES_NO_THREAD
    pthread_t t;
    if (!full && !Q.runs) {
        if (pthread_create(&t, NULL, times_thread, NULL) == 0) { pthread_detach(t); Q.runs = 1; }
        else Q.n = 0;
    }
#endif
    pthread_mutex_unlock(&g_mu);
    if (full) TG_LOG(H, TG_WARN, "recording: too many at once: this one keeps DJI's times");
}

void rec_times_stopped(void)
{
    pthread_mutex_lock(&g_mu);
    if (Q.n && !Q.r[Q.n - 1].t1) Q.r[Q.n - 1].t1 = now_ns(CLOCK_MONOTONIC);
    pthread_mutex_unlock(&g_mu);
}
