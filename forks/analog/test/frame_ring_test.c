// SPDX-License-Identifier: AGPL-3.0-or-later
/* frame_ring_test: the ring takes no more memory than it should, keeps the order, rides out a short stop of the decoder, and
 * says how full it was */
#include <stdio.h>
#include <string.h>

#include "../view/radio.h"
#include "../view/frame_ring.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

#define FRAME_US (3966 * 1e6 / RADIO_RATE)      /* all four antennas */

static unsigned g_place[FRAME_RING], g_next, g_lost, g_want;

static unsigned g_top;                 /* the highest place written, + 1 */

static void arrives(frame_ring_t *r) {
    frame_ring_restart(r);
    if (frame_ring_full(r)) { g_lost++; g_next++; return; }
    g_place[frame_ring_in(r)] = g_next++;
    if (frame_ring_in(r) >= g_top) g_top = frame_ring_in(r) + 1;
    frame_ring_put(r);
}

static void decoded(frame_ring_t *r) {
    if (frame_ring_empty(r)) return;
    const unsigned got = g_place[frame_ring_out(r)];
    CHECK(got >= g_want);
    g_want = got + 1;
    r->rd++;
}

/* The decoder stands still for so long, then takes two for each that comes. Frames lost */
static unsigned stop_of(frame_ring_t *r, double ms) {
    const unsigned before = g_lost;
    for (double t = 0; t < ms * 1000; t += FRAME_US) arrives(r);
    for (int i = 0; i < 1000; i++) { arrives(r); decoded(r); decoded(r); }
    CHECK(frame_ring_empty(r));
    return g_lost - before;
}

int main(void) {
    frame_ring_t r = { 0 };
    const double mb = FRAME_RING * sizeof(radio_frame_t) / 1e6;
    printf("%u frames, %.2f MB, %.1f ms\n", FRAME_RING, mb, FRAME_RING * FRAME_US / 1e3);
    CHECK(mb < 3.2);
    CHECK(frame_ring_empty(&r) && !frame_ring_full(&r) && frame_ring_most(&r) == 0);
    CHECK(stop_of(&r, 1) == 0 && frame_ring_most(&r) < 8);
    CHECK(g_top < 16);                                  /* a decoder that keeps up: the rest is never written */
    r = (frame_ring_t){ .wr = 7, .rd = 6 };
    frame_ring_restart(&r);
    CHECK(r.wr == 7 && r.rd == 6);                      /* the decoder has one: nothing moves */
    r = (frame_ring_t){ 0 };
    CHECK(stop_of(&r, 20) == 0);
    const unsigned most = frame_ring_most(&r);
    CHECK(most >= 77 && most < FRAME_RING);
    CHECK(frame_ring_most(&r) == 0);                    /* since the last call */
    CHECK(stop_of(&r, 40) > 0 && frame_ring_most(&r) == FRAME_RING);
    printf("frame_ring: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
