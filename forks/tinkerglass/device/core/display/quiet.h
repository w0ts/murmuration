/*
 * quiet.h: Back right after the home screen has gone from over an armed aircraft. Somebody who wants the picture back presses
 * more than once, and a second press would open the home screen over it again. So for QUIET_BACK_MS, from the moment its card has
 * gone, however it went (closed, taken away because it hung, crashed), Back opens nothing. Never longer: a dropped press does not
 * start the time again. Not on the ground, and never for another key.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef QUIET_H
#define QUIET_H

#define QUIET_BACK_MS 1000

typedef struct { int home, on; long since; } quiet_t;

/* Every round. home: the home screen's card is on the screen */
static inline void quiet_round(quiet_t *q, int home, int armed, long now) {
    if (q->home && !home) { q->on = armed; q->since = now; }
    q->home = home;
}

/* 1: this press of Back is dropped */
static inline int quiet_drops(const quiet_t *q, int armed, long now) { return q->on && armed && now - q->since < QUIET_BACK_MS; }

#endif
