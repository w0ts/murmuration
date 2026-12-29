/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "levels.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { WEAK = 12, BUSY = 25 /* dB above the noise */, NEAR = 3 };

static int by_value(const void *a, const void *b) { return *(const int *)a - *(const int *)b; }

/* The lower third, not the middle: on a busy field half of the channels are taken */
static int noise(const levels *l) {
    int v[LEVELS_MAX];
    for (int i = 0; i < l->n; i++) v[i] = l->l[i].dbm;
    qsort(v, (size_t)l->n, sizeof *v, by_value);
    return l->n ? v[l->n / 3] : 0;
}

levels levels_parse(const char *text) {
    levels out = { .n = 0 };
    for (const char *p = text; *p && out.n < LEVELS_MAX; p += strcspn(p, "\n"), p += *p == '\n') {
        level e;
        int end = 0, now;
        if (sscanf(p, "now %d", &now) == 1) { out.now = now; continue; }
        if (sscanf(p, "say %63[^\n]", out.say) == 1 || sscanf(p, "live %15[^\n]", out.live) == 1) continue;
        if (sscanf(p, "%d %d %d%n", &e.mhz, &e.dbm, &e.video, &end) != 3 || (p[end] != '\n' && p[end])) continue;
        if (e.mhz < 5000 || e.mhz > 6100 || e.dbm < -140 || e.dbm > 20) continue;
        out.l[out.n++] = e;
    }
    out.floor = noise(&out);
    return out;
}

int levels_now(const levels *l, int mhz) { return l->now && abs(l->now - mhz) <= NEAR; }

heard levels_at(const levels *l, int mhz) {
    const level *best = NULL;
    for (int i = 0; i < l->n; i++)
        if (abs(l->l[i].mhz - mhz) <= NEAR && (!best || abs(l->l[i].mhz - mhz) < abs(best->mhz - mhz))) best = &l->l[i];
    if (!best) return (heard){ HEARD_NOT, 0 };
    const int over = best->dbm - l->floor;
    return (heard){ best->video ? HEARD_VIDEO : over >= BUSY ? HEARD_BUSY : over >= WEAK ? HEARD_WEAK : HEARD_FREE, best->dbm };
}
