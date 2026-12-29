/*
 * track.h: walks over the pictures of a MOV or MP4 with its index. The index stays in the file: of each of its tables only
 * a few KB are in memory, however long the recording is. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_TRACK_H
#define PLAYER_TRACK_H

#include "boxes.h"

enum { T_TIMES /* stts */, T_SHIFTS /* ctts */, T_RUNS /* stsc */, T_SIZES /* stsz */, T_CHUNKS /* stco, co64 */, T_KEYS /* stss */, TABLES };
enum { WINDOW = 4096, KEYS = 32 };

typedef struct {
    part_of box;
    int head, width;                /* bytes before the first entry, bytes of one */
    uint32_t n, first, have;        /* entries; the ones in `b` */
    uint8_t b[WINDOW];
} table;

/* A place in it, and what is known of the picture there */
typedef struct {
    uint32_t n, size, chunk, in_chunk, per_chunk, run, times_i, times_left, step, shifts_i, shifts_left, keys_i;
    int32_t shift;
    int64_t decode, at;             /* in 1/scale s; where it is in the file */
    int key;
} place;

typedef struct {
    int fd;
    uint32_t scale, pictures, same_size;
    int64_t zero;                   /* the time of the first one shown */
    table t[TABLES];
    place keys[KEYS];               /* the last key pictures that were passed, for the next search: backwards there are many */
    int nkeys;
    int64_t passed;                 /* us: there is no other one between the last of them and that */
} track;

int track_open(track *t, int fd, part_of stbl, uint32_t scale);     /* 1, or 0: its tables are broken */
int track_first(track *t, place *p);                                /* 1; 0: none, or broken */
int track_step(track *t, place *p);                                 /* 1; 0: that was the last; -1: broken */
int64_t track_us(const track *t, const place *p);                   /* when it is shown */
int64_t track_decode_us(const track *t, const place *p);            /* no later one is shown before that */
int track_find(track *t, int64_t us, place *p);                     /* the key picture at or before that. 1, or 0 */
int track_reorders(track *t);

#endif
