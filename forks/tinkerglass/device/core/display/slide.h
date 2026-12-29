/*
 * The popup's slide: where the card is `t` ms into a slide of `dur` ms from `from` to `to`
 * (ease-out cubic: fast at first, settling on `to`).
 *
 * A card at an edge of the screen comes from that edge and leaves to it: also a large one that lies nearer to the left edge than
 * to the right one. Every other one comes from the right and is just gone. The way out is the way in, backwards.
 *
 * Its time is the UI's rounds added up, each counted as SLIDE_STEP_MS at most: a slow round makes
 * the slide longer instead of making the card jump.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef SLIDE_H
#define SLIDE_H

#define SLIDE_FRAME_MS 17
#define SLIDE_STEP_MS 34    /* two frames of the 60 Hz panel */

static inline long slide_time(long t, long round) {
    return t + (round < 0 ? 0 : round > SLIDE_STEP_MS ? SLIDE_STEP_MS : round);
}

static inline int slide_x(int from, int to, long t, long dur) {
    if (t >= dur) return to;
    if (t <= 0) return from;
    double u = 1.0 - (double)t / (double)dur;
    double x = to + (from - to) * u * u * u;
    return (int)(x < 0 ? x - 0.5 : x + 0.5);
}

typedef enum { SLIDE_RIGHT, SLIDE_LEFT, SLIDE_TOP, SLIDE_FOOT } slide_edge;
typedef struct { int x, y; } slide_pos;

/* It lies there on purpose: a flat card in the upper or lower half, an upright one in the left or right half */
static inline int slide_large_left(int x, int w, int h, int screen_w, int screen_h) { return w > screen_w / 2 && h > screen_h / 2 && x < screen_w - x - w; }
static inline int slide_at_edge(int x, int w, int h, int screen_w, int screen_h) {
    return w <= screen_w / 2 || h <= screen_h / 2 || slide_large_left(x, w, h, screen_w, screen_h);
}

static inline slide_edge slide_from(int x, int y, int w, int h, int screen_w, int screen_h) {
    if (w > screen_w / 2 && h <= screen_h / 2) return y + h / 2 < screen_h / 2 ? SLIDE_TOP : SLIDE_FOOT;
    if (slide_large_left(x, w, h, screen_w, screen_h)) return SLIDE_LEFT;
    return w <= screen_w / 2 && x + w / 2 < screen_w / 2 ? SLIDE_LEFT : SLIDE_RIGHT;
}

/* t ms into its way in to (x, y) */
static inline slide_pos slide_in(slide_edge e, int x, int y, int w, int h, int screen_w, int screen_h, long t, long dur) {
    slide_pos p = { x, y };
    if (e == SLIDE_RIGHT) p.x = slide_x(screen_w, x, t, dur);
    else if (e == SLIDE_LEFT) p.x = slide_x(-w, x, t, dur);
    else if (e == SLIDE_TOP) p.y = slide_x(-h, y, t, dur);
    else p.y = slide_x(screen_h, y, t, dur);
    return p;
}

#endif
