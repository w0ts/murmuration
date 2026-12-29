// SPDX-License-Identifier: AGPL-3.0-or-later
/* The radio's frames that wait for the decoder: places in a ring, and how full it was. The caller holds a lock. */
#pragma once

/* With all four antennas a frame is 0.26 ms and 32 KiB: 25 ms of a decoder that stands still, 3.1 MiB (it was 256: 66 ms, 8.2 MiB).
 * As many as HDZero has. Not used while the frames go straight to the decoder (radio_direct). */
#define FRAME_RING 96u

typedef struct { unsigned wr, rd, most; } frame_ring_t;

static inline int frame_ring_empty(const frame_ring_t *r) { return r->wr == r->rd; }
static inline int frame_ring_full(const frame_ring_t *r) { return r->wr - r->rd >= FRAME_RING; }
static inline unsigned frame_ring_in(const frame_ring_t *r) { return r->wr % FRAME_RING; }      /* the place of the next one, unless full */
static inline unsigned frame_ring_out(const frame_ring_t *r) { return r->rd % FRAME_RING; }     /* of the oldest, unless empty */
static inline void frame_ring_put(frame_ring_t *r) {
    r->wr++;
    if (r->wr - r->rd > r->most) r->most = r->wr - r->rd;
}
/* Before the writer asks for a place: an empty ring starts over, so that a decoder that keeps up leaves most of it untouched, and
 * what is never written is no memory in use. The decoder holds no place then: it gives its one back with rd++ */
static inline void frame_ring_restart(frame_ring_t *r) { if (frame_ring_empty(r)) r->wr = r->rd = 0; }
/* The most that waited since the last call */
static inline unsigned frame_ring_most(frame_ring_t *r) {
    const unsigned most = r->most;
    r->most = r->wr - r->rd;
    return most;
}
