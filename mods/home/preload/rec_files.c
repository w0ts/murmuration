/*
 * rec_files.c: see rec_files.h.
 *
 * DJI's muxer puts each frame on a grid by its gap to the one before. A gap rounds up more often than down, so its files play
 * slow: by 4 to 11 % (measured by the Analog and OpenOFDM mods). Only the times are written, in place (movtime.c), only after
 * the recording is over and only when they add up. What is about to be written is noted first (recorder.times): after a power cut
 * in the middle it is written once more, else the file would play with old and new times mixed.
 *
 * After record.c of the Analog mod (MacieGx and others) and rec_times.c of OpenOFDM.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dirent.h>
#include <fcntl.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "movtime.h"
#include "radio_obey.h"
#include "rec_files.h"

#ifndef REC_DCIM                        /* tests have their own */
#define REC_DCIM   "/mnt/media_rw/sdcard0/DCIM"
#endif
#define FILE_NOTE  RADIO_ROOT "/data/home/recorder.times"
#define TRIES_MAX  3                    /* times that cannot be written, a card with a fault: over all starts */
#define FILES_MAX  8                    /* of one recording: DJI begins a new one every 4 GB */
#define FRAMES_MIN 150
#define LATE_MS    1800.0               /* locked: the start's and the stop's delay */
#define EARLY_MS   500.0
#define DRIFT      5.0                  /* ms a second: single frames get lost all along */
#define LOST_MAX   1.5                  /* spread: slots a frame; more than a third lost: something else is wrong */
#define SLACK      0.5                  /* s the frames may come short of a slot each */
#define FIRST      0.2                  /* s from the file's whole second of its making to its first frame, on average */
#define MAC_EPOCH  2082844800LL         /* 1904 to 1970 */

double rec_period_locked(double wall, unsigned frames, double field) {
    if (frames < FRAMES_MIN || !(field > 0) || !(wall > 0)) return 0;
    for (int k = 1; k <= 4; k++) {
        const double late = (wall - frames * k * field) * 1e3;
        if (late <= LATE_MS + wall * DRIFT && late >= -(EARLY_MS + wall * DRIFT)) return k * field;
    }
    return 0;
}

double rec_period_spread(double wall, unsigned frames, double hole_s, double slot, double slow, int *holes) {
    *holes = 1;
    if (frames < FRAMES_MIN || !(wall > 0)) return 0;
    double p = (wall - hole_s) / frames;
    if (p < slot && hole_s > 0) { *holes = 0; p = wall / frames; }
    if (p > LOST_MAX * slow || frames * slot - wall > SLACK) return 0;
    return p < slot ? slot : p;         /* they cannot come faster */
}

static int is_movie(const char *dir, const char *f) {
    const size_t l = strlen(f);
    return dir[0] != '.' && l > 8 && l <= 14 && strlen(dir) <= 8 && !strncmp(f, "DJI_", 4) && !strcmp(f + l - 4, ".MOV");
}

/* The movies after `from` by name, the newest first; of more than `max` the newest. -1: no folder */
static int after(const char *from, char names[][REC_NAME], int max, int *more) {
    int n = 0;
    DIR *top = opendir(REC_DCIM);
    struct dirent *d, *e;
    if (!top) return -1;
    while ((d = readdir(top))) {
        char dir[300];
        snprintf(dir, sizeof dir, REC_DCIM "/%.80s", d->d_name);
        DIR *sub = d->d_name[0] == '.' ? NULL : opendir(dir);
        while (sub && (e = readdir(sub))) {
            char name[REC_NAME];
            if (!is_movie(d->d_name, e->d_name)) continue;
            snprintf(name, sizeof name, "%.8s/%.14s", d->d_name, e->d_name);
            if (strcmp(name, from) <= 0) continue;
            int i = n < max ? n++ : (*more = 1, max);
            while (i > 0 && strcmp(names[i - 1], name) < 0) { if (i < max) memcpy(names[i], names[i - 1], REC_NAME); i--; }
            if (i < max) memcpy(names[i], name, REC_NAME);
        }
        if (sub) closedir(sub);
    }
    closedir(top);
    return n;
}

int rec_files_last(char last[REC_NAME]) {
    char name[1][REC_NAME] = { "" };
    int more = 0;
    const int n = after("", name, 1, &more);
    memcpy(last, name[0], REC_NAME);
    return n < 0 ? -1 : 0;
}

static int movie_open(const char *name, int flags) {
    char path[300];
    snprintf(path, sizeof path, REC_DCIM "/%s", name);
    return open(path, flags | O_CLOEXEC);
}

/* ---- what is about to be written, on the goggles' own storage: of any boot ---- */
static int note_again(const char *name, const movtime_t *m, double period, int holes, int tries) {
    char text[200];
    snprintf(text, sizeof text, "file=%s\ncreated=%u\nframes=%u\nperiod=%.12f\nholes=%d\ntries=%d\n", name, m->created, m->frames, period, holes, tries);
    return radio_text_store(FILE_NOTE, text);
}
static int note_store(const char *name, const movtime_t *m, double period, int holes) { return note_again(name, m, period, holes, 0); }

void rec_files_forget(void) { (void)unlink(FILE_NOTE); }

/* Written twice is as written once: the time of a frame comes from the note, and from its old one only whether a hole follows it */
int rec_files_finish(const tg_host *H) {
    char text[200], name[REC_NAME], created[16], frames[16], period[32], holes[4], tried[8] = "0";
    movtime_t m;
    int again = 0;
    if (radio_read(FILE_NOTE, text, sizeof text) <= 0) return 1;
    if (!radio_field(text, "file", name, sizeof name) || !radio_field(text, "created", created, sizeof created) || !radio_field(text, "frames", frames, sizeof frames) ||
        !radio_field(text, "period", period, sizeof period) || !radio_field(text, "holes", holes, sizeof holes) || strstr(name, "..")) { rec_files_forget(); return 1; }
    (void)radio_field(text, "tries", tried, sizeof tried);          /* a note of before has none */
    const int fd = movie_open(name, O_RDWR);
    if (fd < 0) return 0;
    movtime_slot(MOVTIME_SLOT);
    if (movtime_read(fd, &m) == 0 && m.created == (uint32_t)strtoul(created, NULL, 10) && m.frames == (uint32_t)strtoul(frames, NULL, 10)) {
        /* counted before it is tried: also a try that never comes back is one */
        const int tries = atoi(tried) + 1, noted = note_again(name, &m, strtod(period, NULL), holes[0] == '1', tries) == 0;
        const int r = movtime_retime(fd, strtod(period, NULL), holes[0] == '1', &m);
        again = r < -1 && noted && tries < TRIES_MAX;
        if (!r) TG_LOG(H, TG_INFO, "recording: the times of %s were cut off, now they are written", name);
        else TG_LOG(H, TG_WARN, "recording: the times of %s were cut off and cannot be written (%d), try %d of %d%s", name, r, tries, TRIES_MAX, again ? "" : ": given up, they stay mixed");
    }
    close(fd);
    if (again) return 0;
    rec_files_forget();
    return 1;
}

int rec_files_times(const tg_host *H, const rec_take *t) {
    char names[FILES_MAX][REC_NAME];
    movtime_t m[FILES_MAX];
    int more = 0, holes = 0;
    unsigned frames = 0;
    double hole_s = 0, start = 0;
    const double slot = MOVTIME_SLOT;
    const int n = after(t->last, names, FILES_MAX, &more);
    if (n <= 0) return 0;
    if (more) { TG_LOG(H, TG_WARN, "recording: more than %d files: times left as they are", FILES_MAX); return 1; }
    movtime_slot(slot);
    for (int i = 0; i < n; i++) {
        const int fd = movie_open(names[i], O_RDONLY), bad = fd < 0 || movtime_read(fd, &m[i]) != 0;
        if (fd >= 0) close(fd);
        if (bad) return 0;              /* DJI is not done with it */
        frames += m[i].frames;
        hole_s += m[i].holes;
    }
    /* The first frame comes 0.3 to 2.3 s after the start, about when the first file was made. Only if that can be true */
    const double wall = (double)(t->t1 - t->t0) / 1e3, made = (double)((int64_t)m[n - 1].created - MAC_EPOCH) + FIRST - (double)t->real0 / 1e3;
    if (!(t->field > 0) && made > 0 && made < 5 && made < wall) start = made;
    const double period = t->field > 0 ? rec_period_locked(wall, frames, t->field)
                                       : rec_period_spread(wall - start, frames, hole_s, slot, 2 * t->slowest, &holes);
    if (!(period > 0)) {
        TG_LOG(H, TG_INFO, "recording: %d files, %u frames in %.1f s: times left as they are", n, frames, wall);
        return 1;
    }
    for (int i = n - 1; i >= 0; i--) {
        movtime_t is;
        if (note_store(names[i], &m[i], period, holes) != 0) TG_LOG(H, TG_WARN, "recording: %s: a power cut now would mix its times", names[i]);
        const int fd = movie_open(names[i], O_RDWR), r = fd < 0 ? -1 : movtime_retime(fd, period, holes, &is);
        if (fd >= 0) close(fd);
        if (r) TG_LOG(H, TG_WARN, "recording: %s not retimed (%d)%s", names[i], r, r == -3 ? ": its times are mixed, tried again soon" : "");
        if (r == -3) return 1;          /* its note stays, for rec_files_finish(). The card has a fault: the others keep their times */
        if (!r) TG_LOG(H, TG_INFO, "recording: %s, %u frames: %.2f s, was %.2f (%.2f ms a frame, holes %.2f s)", names[i], is.frames,
                    is.seconds, m[i].seconds, period * 1e3, is.holes);
    }
    rec_files_forget();
    return 1;
}
