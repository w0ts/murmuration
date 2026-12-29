/* show.h: which picture is on the screen, and when. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef PLAYER_SHOW_H
#define PLAYER_SHOW_H

#include "out.h"
#include "source.h"

enum { RING = 64 /* more than are ever between out_give and out_ready */ };

typedef struct { int picture; int64_t us; } waiting;

/* What is needed to go backwards (back.h) */
typedef struct {
    int on, runs, first;            /* runs: a round is being decoded; first: nothing is before what is kept */
    int fed, got, fresh, every;     /* of this round: all given; came out; kept; every so many pictures */
    int64_t before, key, last, came;        /* the round is for the ones before that; where it began; the last one it is for; the last that came out */
    int64_t group_at, group;        /* the key picture, and pictures from it on */
    int64_t first_at, last_at, shown_at;
    double speed;                   /* pictures a second that come out; 0: not measured yet */
    int dry;                        /* nothing was there when it was due */
    int empty;                      /* rounds without a picture, one after the other */
    unsigned rounds, waits;
} back;

typedef struct {
    source *s;
    source_picture next;            /* read, not given yet */
    int has_next, over, bad;        /* over: the source has no more; bad: it broke off */
    int goes, ended;                /* ended: at the end, or backwards at the start */
    int percent;                    /* of its own speed; less than 0: backwards */
    back b;
    int64_t at;                     /* of the picture on the screen, or where a jump goes to */
    int searching;                  /* after a jump: pictures before `at` are not shown */
    waiting spare;                  /* while searching: the last one before it, for a jump behind the last picture */
    waiting q[PICTURES_MAX];
    int n;
    uint32_t number, valid_from;    /* pictures from before a jump are not shown */
    int64_t times[RING];
    int64_t clock_us, clock_at;     /* this time of the recording is at that time of ours */
    int64_t heard, asked;           /* when a picture last came; when the jump was asked for */
    unsigned shown, late;
    const char *why;                /* it cannot go on */
} show;

int show_begin(show *w, source *s, int64_t from_us, int percent, int64_t now);       /* times: us. 0, or -1: no memory */
void show_jump(show *w, int64_t us, int64_t now);
void show_go(show *w, int goes, int64_t now);
void show_speed(show *w, int percent, int64_t now);
int64_t show_step(show *w, int64_t now);        /* returns when it must be called again, if nothing happens before */
void show_end(show *w);

void show_put(show *w, waiting p, int64_t now);  /* on the screen with it */
int64_t show_gone(const show *w, int64_t now);  /* how much of the recording has passed since clock_us, whichever way */

#endif
