/*
 * recorder.h: one recorder for all receivers. It lives in the home mod, in DJI's UI, where DJI's own recorder can be reached;
 * a receiver's part in DJI's UI only says what its picture is like. The same file is in each fork that uses it; the original is
 * the home mod's (mods/home/radio), test/run.sh compares them.
 *
 * How a receiver uses it, from its worker, a few times a second:
 *
 *   static recorder_use u;
 *   const recorder_picture p = { .me = "fpvos", .on = my_picture_runs };
 *   if (!recorder_is_homes(&u, host, &p)) ...its own recorder, as without the home screen...
 *
 * Who records is settled when a picture begins (within a few seconds) and stays so until it ends: never both. While it is the
 * home mod's, the receiver starts and stops nothing, passes Record on to the next one, and does not serve run/radio/record.
 * A receiver that does not know this file says nothing here, and the home mod then leaves the recorder and its keys alone.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_RECORDER_H
#define RADIO_RECORDER_H

#include "tg.h"

#define RADIO_RECORD_WHY_FILE "run/radio/record.why"     /* boot source why: why the last recording did not begin, or ended by itself */
#define RECORDER_SERVICE "home.recorder"
#define RECORDER_VERSION 1

typedef struct {
    const char *me;                 /* as in run/radio/want */
    int on;                         /* my picture is on, or about to come */
    unsigned num, den;              /* pictures a second, when the panel is locked to exactly them (60000/1001, 60/1, 50/1): then
                                     * every one is recorded. 0/0: not so, or not known: every second refresh is, as DJI does it */
    unsigned slowest_us;            /* the longest a refresh may last then; 0: 10000, the panel's own */
    int mine;                       /* my own recorder has begun one meanwhile: it stays with me */
    int hold;                       /* the panel is about to be set: do not begin just now. Not obeyed for long */
} recorder_picture;

typedef struct {
    int (*picture)(const recorder_picture *p);  /* at least once a second. 0: taken */
    int (*runs)(void);                          /* DJI's recorder runs, or is about to. Any thread */
} recorder_api;

typedef struct { const recorder_api *api; int was, asked; } recorder_use;
enum { RECORDER_ASKS = 20 };        /* DJI's UI started again under a picture: the home mod may be up a little later than we are */

static inline int recorder_is_homes(recorder_use *u, const tg_host *host, const recorder_picture *p) {
    const recorder_api *api = __atomic_load_n(&u->api, __ATOMIC_ACQUIRE);
    if (p->on && !u->was) u->asked = 0;
    if (api) {
        (void)api->picture(p);
        if (!p->on) __atomic_store_n(&u->api, (const recorder_api *)0, __ATOMIC_RELEASE);
    } else if (p->on && !p->mine && u->asked < RECORDER_ASKS) {
        u->asked++;
        api = host->service_get ? (const recorder_api *)host->service_get(RECORDER_SERVICE, RECORDER_VERSION) : 0;
        if (api && api->picture(p) != 0) api = 0;
        __atomic_store_n(&u->api, api, __ATOMIC_RELEASE);
    }
    u->was = p->on;
    return api != 0;
}

/* For the keys, from any thread: it is the home mod's now */
static inline const recorder_api *recorder_homes(const recorder_use *u) { return __atomic_load_n(&u->api, __ATOMIC_ACQUIRE); }

#endif
