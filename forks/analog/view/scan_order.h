/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * scan_order.h: in which order a scan listens to the channels of spec_build_table(). The table itself stays sorted by MHz: the
 * live spectrum, the cleanest channel and the clusters need it so.
 */
#ifndef TG_ANALOG_SCAN_ORDER_H
#define TG_ANALOG_SCAN_ORDER_H
#include "../spectrum.h"

#define SCAN_SAME_MHZ 2             /* the receiver takes in 10 MHz: so near is the same */

static inline int scan_same(int mhz, int other) { return abs(mhz - other) <= SCAN_SAME_MHZ; }

/* The table's slots in order[]. shown: band after band, channel 1 to 8, as Home shows them; each is followed at once by those that are the
 * same, wherever they are shown. Else by MHz */
static inline void scan_order(const analog_spec_t *s, int shown, uint8_t order[SPEC_MAX])
{
    uint8_t in[SPEC_MAX] = { 0 };
    int n = 0;
    if (shown)
        for (int b = 0; b < ANALOG_BANDS; b++) for (int c = 0; c < 8; c++) {
            int at = 0;
            while (at < s->count && s->freq[at] != ANALOG_MHZ[b][c]) at++;
            if (at == s->count || in[at]) continue;
            order[n++] = (uint8_t)at; in[at] = 1;
            for (int i = 0; i < s->count; i++) if (!in[i] && scan_same(s->freq[i], s->freq[at])) { order[n++] = (uint8_t)i; in[i] = 1; }
        }
    for (int i = 0; i < s->count; i++) if (!in[i]) order[n++] = (uint8_t)i;
}

/* The channels that Home shows, in MHz, in that order. How many */
static inline int scan_shown(uint16_t at[SPEC_MAX])
{
    analog_spec_t s;
    uint8_t order[SPEC_MAX];
    spec_build_table(&s, 1);
    scan_order(&s, 1, order);
    for (int i = 0; i < s.count; i++) at[i] = s.freq[order[i]];
    return s.count;
}
#endif
