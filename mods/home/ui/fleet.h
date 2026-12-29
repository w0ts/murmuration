/*
 * fleet.h: the user's aircraft and what was used last. One text file, written whole or not at all.
 *
 *   resume=<0|1>
 *   analog=raven                           Raven receives analog video; without it Analog does
 *   last=<source>|<channel>|<name>
 *   receiver=<source>|<channel>            the channel last used without an aircraft
 *   craft=<source>|<channel>|<name>        in the order of the screen
 *   paired=<0|1>|<until>|<id>              about the craft above it: connect by itself, do not ask before, which device
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_FLEET_H
#define HOME_FLEET_H

#include <stdint.h>

#include "channels.h"

#define FLEET_FILE "data/home/aircraft"     /* under /data/tinkerglass */
#define FLEET_MAX  12
#define NAME_MAX_LEN 24
#define CRAFT_ID   24

typedef struct {
    int src;
    char channel[8], name[NAME_MAX_LEN + 1];    /* name "": a receiver without an aircraft */
    char id[CRAFT_ID];                          /* which device it is, once it was recognised (seen.h); "": not known */
    int self;                                   /* connect by itself when it is switched on */
    int64_t later;                              /* not to be asked about before then, in seconds of the clock */
    int here, answered;                         /* not saved: it is on; and the user has answered that */
    char not_id[CRAFT_ID];                      /* not saved: the user said that it is not this device */
} craft;

typedef struct {
    craft c[FLEET_MAX], last;
    int n, resume, has_last, raven;
    char receiver[SRC_COUNT][8];                /* its last channel */
    int used[SRC_COUNT];                        /* it was: before that the channel is only the usual one */
} fleet;

fleet fleet_empty(void);
fleet fleet_parse(const char *text);                    /* lines that make no sense are left out */
fleet fleet_load(const char *path);
int fleet_store(const char *path, const fleet *f);      /* 0, or -1: the file before it stands */

fleet fleet_with(const fleet *f, int i, const craft *c);    /* i == n: a new one */
fleet fleet_without(const fleet *f, int i);
fleet fleet_first(const fleet *f, int i);                   /* moved to the front */

const char *fleet_engine(const fleet *f, int src);          /* who receives it: the name in run/radio/want */
int craft_same(const craft *a, const craft *b);

#endif
