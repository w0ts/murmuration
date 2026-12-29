/*
 * slot_ring.h: places for the radio's slots, in memory of their own, so that a ring that was made long can become short and
 * the rest really goes back to the system (free() of a part does not exist).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_SLOT_RING_H
#define FPVOS_SLOT_RING_H

#include <stddef.h>
#include <stdint.h>
#include <sys/mman.h>
#include <unistd.h>

typedef struct {
    uint8_t *mem;
    uint32_t slots, mapped;     /* in use; not given back yet */
    uint32_t first;             /* the count that has place 0 */
    size_t   slot_bytes;        /* whole pages */
} slot_ring;

static inline int slot_ring_open(slot_ring *r, uint32_t slots, size_t slot_bytes) {
    void *m = mmap(NULL, slots * slot_bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    *r = (slot_ring){ .mem = m == MAP_FAILED ? NULL : m, .slots = slots, .mapped = slots, .slot_bytes = slot_bytes };
    return r->mem ? 0 : -1;
}

/* at: a count that only grows, of what came or of what was taken */
static inline uint32_t slot_ring_place(const slot_ring *r, uint32_t at) { return (at - r->first) % r->slots; }
static inline uint8_t *slot_ring_at(const slot_ring *r, uint32_t at) { return r->mem + (size_t)slot_ring_place(r, at) * r->slot_bytes; }

/* Under the queue's lock, before a slot is put in: an empty ring starts over. With a decoder that keeps up the same few places
 * are used again and again; the others are never written and are no memory in use */
static inline void slot_ring_restart(slot_ring *r, uint32_t head, uint32_t tail) { if (head == tail) r->first = head; }

/* Under the queue's lock. Only while nothing waits: places move. 1: from now on `slots` are used, and slot_ring_give_back() is due */
static inline int slot_ring_shrink(slot_ring *r, uint32_t head, uint32_t tail, uint32_t slots) {
    if (!r->mem || head != tail || slots >= r->slots) return 0;
    r->slots = slots;
    return 1;
}

/* KB of it that were in RAM (what was in the swap comes on top), or -1: could not be given back */
static inline long slot_ring_give_back(slot_ring *r) {
    const size_t page = (size_t)sysconf(_SC_PAGESIZE), len = (r->mapped - r->slots) * r->slot_bytes;
    uint8_t *from = r->mem + r->slots * r->slot_bytes;
    long pages = 0;
    for (size_t at = 0; at < len; at += 64 * page) {
#ifdef __APPLE__
        char in[64];
#else
        unsigned char in[64];
#endif
        const size_t n = len - at < 64 * page ? len - at : 64 * page;
        if (mincore(from + at, n, in) != 0) break;
        for (size_t i = 0; i < n / page; i++) pages += in[i] & 1;
    }
    if (!len || munmap(from, len) != 0) return len ? -1 : 0;
    r->mapped = r->slots;
    return pages * (long)(page / 1024);
}

static inline void slot_ring_close(slot_ring *r) {
    if (r->mem) munmap(r->mem, r->mapped * r->slot_bytes);
    r->mem = NULL;
}

#endif
