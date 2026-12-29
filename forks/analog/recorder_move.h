/*
 * recorder_move.h: a receiver with a recorder of its own can leave it to the home screen's (recorder.h). It does so only when it
 * is named in the file config/home_records, some words like "analog raven open_ofdm"; without the file it records as ever.
 * Looked up when its picture begins, and so until that ends.
 *
 * One that keeps Record to itself (HDZero: its own lossless format, the pilot's switch, the panel first) has Home's recorder do
 * only what it asks for: recorder_ask_is_homes() and recorder_ask().
 *
 * The same file is in each fork that uses it; the original is the home mod's (mods/home/radio), test/run.sh compares them.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_RECORDER_MOVE_H
#define RADIO_RECORDER_MOVE_H

#include <string.h>
#include <unistd.h>

#include "radio_obey.h"
#include "recorder.h"

#define RECORDER_MOVED_FILE  "config/home_records"
#define RECORDER_OWED_FILE   "data/home/recorder.owed"  /* there while Home has something of DJI's recorder changed */
#define RECORDER_ASK_SERVICE "home.recorder.ask"
#define RECORDER_ASK_VERSION 1

typedef struct {
    recorder_api api;               /* first: picture() as in recorder.h, but Record stays the receiver's */
    int (*ask)(const char *me, int on);     /* 0: taken. For whoever has the picture; carried out by Home's worker at once */
} recorder_ask_api;

typedef struct { recorder_use use; int was, moved; } recorder_move;

static inline int recorder_moved(const char *me) {
    char text[200], *at = text;
    const long n = radio_read(RADIO_ROOT "/" RECORDER_MOVED_FILE, text, sizeof text);
    if (n <= 0) return 0;
    for (char *w; (w = strsep(&at, " \t\r\n,"));) if (!strcmp(w, me)) return 1;
    return 0;
}

/* Its own rate and capture must not be "given back" now: they are Home's */
static inline int recorder_home_owes(void) { return access(RADIO_ROOT "/" RECORDER_OWED_FILE, F_OK) == 0; }

static inline int recorder_move_is_homes(recorder_move *m, const tg_host *host, const recorder_picture *p) {
    if (p->on && !m->was) m->moved = recorder_moved(p->me);
    m->was = p->on;
    return m->moved && recorder_is_homes(&m->use, host, p);
}

static inline const recorder_ask_api *recorder_ask_get(const tg_host *host) {
    return host && host->service_get ? (const recorder_ask_api *)host->service_get(RECORDER_ASK_SERVICE, RECORDER_ASK_VERSION) : 0;
}

static inline const void *recorder_ask_only(const tg_host *host, int set) {
    static const tg_host *h;
    if (set) h = host;
    const recorder_ask_api *a = recorder_ask_get(h);
    return a ? &a->api : 0;
}
static inline const void *recorder_ask_found(const char *name, int version) { (void)name; (void)version; return recorder_ask_only(0, 0); }

static inline int recorder_ask_is_homes(recorder_move *m, const tg_host *host, const recorder_picture *p) {
    const tg_host asks = { .service_get = recorder_ask_found };
    (void)recorder_ask_only(host, 1);
    return recorder_move_is_homes(m, &asks, p);
}

/* 0: Home's recorder has it to do now */
static inline int recorder_ask(const tg_host *host, const char *me, int on) {
    const recorder_ask_api *a = recorder_ask_get(host);
    return a ? a->ask(me, on) : -1;
}

#endif
