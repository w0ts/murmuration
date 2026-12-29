/*
 * way_in.h: our home screen (mods/home) is the way to everything of ours, so the More menu does not name the console
 * (core.settings). It does as soon as Home is no way in: not installed, or it did not start, or it ended by itself, or it cannot
 * open its page. Looked at anew each time that menu opens.
 *
 *  - What tells is Home's record in RAM (tg_life.h): who it is, TG_LIFE_DONE once it has closed as it should, and
 *    TG_LIFE_BLIND while its page cannot be opened.
 *  - Home that was asked for and has left no new record after WAY_COMES_MS did not start.
 *  - Never asked for since power-on: nothing says that it cannot start. Left or Back on DJI's screen asks for it.
 *  - In rescue core.menu is not loaded: the rescue menu has the screen.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef WAY_IN_H
#define WAY_IN_H

#include "tg_life.h"

#define WAY_HOME_RECORD "/tinkerglass-home-life"   /* in TG_PATH_RAM_TMP; mods/home/ui/life.c */
#define WAY_COMES_MS 3000

typedef struct { tg_life l; int lives; } way_record;        /* no record: l.pid 0 */
typedef struct { int asked; int64_t at; tg_life before; } way_watch;

/* Another Home than the one before the request */
static inline int way_came(const way_watch *w, const way_record *r) {
    return r->l.pid != w->before.pid || r->l.start != w->before.start;
}

/* Home was asked for. One that lives only shows itself, and writes no new record */
static inline void way_asked(way_watch *w, const way_record *r, int64_t now) {
    if (r->lives) *w = (way_watch){ 0 };
    else if (!w->asked || way_came(w, r)) *w = (way_watch){ 1, now, r->l };     /* pressed again, and none came since: the first time counts */
}

/* 1: Home is a way in */
static inline int way_home(way_watch *w, const way_record *r, int installed, int64_t now) {
    if (!installed) return 0;
    if (r->lives) return r->l.how != TG_LIFE_BLIND;
    if (w->asked && way_came(w, r)) *w = (way_watch){ 0 };
    if (w->asked && now - w->at >= WAY_COMES_MS) return 0;
    return !r->l.pid || r->l.how == TG_LIFE_DONE;
}

#endif
