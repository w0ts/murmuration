/*
 * movtime.h — the frame times of a finished MOV, rewritten in place (movtime.c).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_MOVTIME_H
#define FPVOS_MOVTIME_H

#include <stdint.h>

typedef struct {
    uint32_t frames, created; /* created: as in mvhd, s since 1904 */
    uint32_t holes;           /* gaps longer than TG_RECORD_HOLE_US: frames are missing there */
    double   seconds, hole_s; /* what the file lasts, and its holes together */
    double   grid;            /* its shortest gap, s: the slot of DJI's muxer */
} movtime_t;

/* A MOV of one video track whose times can be rewritten without moving a byte: 0, else -1 */
int movtime_read(int fd, movtime_t *out);

/* Each frame lasts `period` s, and a hole `hole` times what it did. The sample counts and every box keep their size.
 * 0; -1 for a file that is not such a MOV or cannot take these times (nothing written), -2 for a failed write after which
 * the file is as it was, -3 when it could not be put back: it plays, but some of its times are old and some new.
 * `out`: the file after it. */
int movtime_retime(int fd, double period, double hole, movtime_t *out);

#endif
