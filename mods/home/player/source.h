/*
 * source.h: where the player's pictures come from. A source gives the next encoded picture with its time, and can jump.
 * Another kind of recording is one more function in source.c's list; the player knows nothing else of it.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_SOURCE_H
#define PLAYER_SOURCE_H

#include <stddef.h>
#include <stdint.h>

enum { SOURCE_H264, SOURCE_H265 };
enum { SOURCE_NOT_MINE = 1, SOURCE_OK = 0, SOURCE_BAD = -1 };     /* what opening says */
enum { NEXT_PICTURE = 1, NEXT_END = 0, NEXT_BAD = -1 };

/* data, cap: the caller's. In it one whole picture with start codes (Annex B); a key picture has its parameter sets before it */
typedef struct {
    uint8_t *data;
    size_t cap, len;
    int64_t us;             /* when it is shown; the first picture of the recording is 0 */
    int64_t decode_us;      /* no picture from here on is shown before that */
    int key;
} source_picture;

typedef struct source source;
struct source {
    int codec, w, h;        /* as it is shown */
    int wide, high;         /* the shape of one of its pixels; 0: square */
    int coded_w, coded_h;   /* as the decoder writes it: at least that */
    int reorders;           /* pictures are not stored in the order they are shown in */
    int64_t us;             /* the length */
    int64_t frame_us;       /* from one picture to the next, on the whole */
    int (*next)(source *s, source_picture *p);      /* in the order they are decoded in. NEXT_BAD: this and all after it cannot be read */
    int (*jump)(source *s, int64_t us);             /* the next one is the key picture at or before that time. 0, or -1 */
    void (*close)(source *s);
    void *own;
};

int source_open(source *s, const char *path, const char **why);     /* 0, or -1 and why, for the screen */
void source_close(source *s);

/* the kinds: SOURCE_OK, SOURCE_NOT_MINE, or SOURCE_BAD and why */
int mov_open(source *s, const char *path, const char **why);

#endif
