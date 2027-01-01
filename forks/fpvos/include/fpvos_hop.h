/*
 * fpvos_hop.h: the air unit's control message in its burst's header, and in it the announcement that it changes to another channel.
 *
 * Every burst's header has seven bytes for the air unit's radio to tell ours something: byte 0 a check over the rest, byte 1 the command
 * (low half) and with byte 2's lowest bit a count-down of up to 16 bursts, byte 2 above it the length, then the payload. They are sent in
 * the clear, a bit a tone (docs/architecture.md, "The header"), so that is read here: from the header symbols by the channel, as the DSP
 * leaves them. The error correction's bits behind them are not needed: a hop is told 16 times over, and two of them that agree
 * are enough.
 *
 * Integers only, no I/O: for the modem's two M7s and the host test.
 *
 * Parts of this file are derived from Open8030 (https://github.com/gehee/Open8030): the check of the control
 * message, from src/mac.c.
 * Copyright (c) 2026 mh1412 and contributors. MIT License; see LICENSES/MIT-Open8030.txt.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND MIT
 */
#ifndef FPVOS_HOP_H
#define FPVOS_HOP_H

#include <stdint.h>

#define FPVOS_HOP_BITS      52u     /* of the message that are sent: all but byte 6's upper half */
#define FPVOS_HOP_COPIES    4u      /* read of each: 5 MHz has 2, 10 MHz 4, 20 and 40 MHz 8 */
#define FPVOS_HOP_COMMAND   4u
#define FPVOS_HOP_NO        0       /* what fpvos_hop_read() says: another command, or none, */
#define FPVOS_HOP_UNREAD    (-1)    /* or this one, but it did not come right */

/* The channels we may use, MHz, by their number in the air unit's table */
static inline uint32_t fpvos_hop_mhz(uint32_t channel) {
    return channel == 23u ? 5740u : channel == 24u ? 5770u : channel == 25u ? 5805u : channel == 15u ? 5839u : 0u;
}
static inline uint32_t fpvos_hop_channel(uint32_t mhz) {
    return mhz == 5740u ? 23u : mhz == 5770u ? 24u : mhz == 5805u ? 25u : mhz == 5839u ? 15u : 0u;
}

/* Where each bit is: the place in header symbol 1's row (5 MHz: 432 on is symbol 2's), | 0x8000: a 1 is positive there. At 5 MHz some
 * bits have been equal to their neighbour in all that was recorded, so of these pairs it is not known whose place is whose: both have
 * all four, and fpvos_hop_message() knows what they are. 20 and 40 MHz have the same tones. */
static const uint16_t k_fpvos_hop5[FPVOS_HOP_BITS][4] = {
    { 0x8073, 0x028a, 0x8073, 0x028a }, { 0x00dc, 0x02f5, 0x00dc, 0x02f5 }, { 0x81d1, 0x022c, 0x81d1, 0x022c }, { 0x81d5, 0x81ef, 0x81d5, 0x81ef },
    { 0x8080, 0x818b, 0x8080, 0x818b }, { 0x80a7, 0x80cf, 0x80a7, 0x80cf }, { 0x807b, 0x00b5, 0x80fc, 0x832d }, { 0x807b, 0x00b5, 0x80fc, 0x832d },
    { 0x002a, 0x00db, 0x002a, 0x00db }, { 0x82ec, 0x8306, 0x82ec, 0x8306 }, { 0x01bf, 0x826b, 0x01bf, 0x826b }, { 0x8226, 0x825b, 0x8226, 0x825b },
    { 0x0084, 0x00ff, 0x0084, 0x00ff }, { 0x00c1, 0x02ad, 0x00c1, 0x02ad }, { 0x80cc, 0x0116, 0x80cc, 0x0116 }, { 0x8067, 0x00b9, 0x8067, 0x00b9 },
    { 0x0033, 0x0094, 0x00d0, 0x0182 }, { 0x0033, 0x0094, 0x00d0, 0x0182 }, { 0x81e8, 0x0223, 0x81e8, 0x0223 }, { 0x01e6, 0x8233, 0x01e6, 0x8233 },
    { 0x0104, 0x0113, 0x82a7, 0x82ed }, { 0x0104, 0x0113, 0x82a7, 0x82ed }, { 0x00ac, 0x8109, 0x0198, 0x02b7 }, { 0x00ac, 0x8109, 0x0198, 0x02b7 },
    { 0x82a5, 0x82d3, 0x82a5, 0x82d3 }, { 0x80e1, 0x032b, 0x80e1, 0x032b }, { 0x81c4, 0x8228, 0x81c4, 0x8228 }, { 0x01e7, 0x027a, 0x01e7, 0x027a },
    { 0x80d6, 0x0165, 0x80d6, 0x0165 }, { 0x0184, 0x81a7, 0x0184, 0x81a7 }, { 0x0015, 0x02d2, 0x0015, 0x02d2 }, { 0x0040, 0x8087, 0x0040, 0x8087 },
    { 0x011d, 0x02c1, 0x011d, 0x02c1 }, { 0x8137, 0x0325, 0x8137, 0x0325 }, { 0x8208, 0x0230, 0x8208, 0x0230 }, { 0x81ea, 0x8214, 0x81ea, 0x8214 },
    { 0x804e, 0x80b2, 0x804e, 0x80b2 }, { 0x013c, 0x032e, 0x013c, 0x032e }, { 0x0173, 0x831b, 0x0173, 0x831b }, { 0x0056, 0x830a, 0x0056, 0x830a },
    { 0x0046, 0x0197, 0x0046, 0x0197 }, { 0x8106, 0x02d9, 0x8106, 0x02d9 }, { 0x81cd, 0x027d, 0x81cd, 0x027d }, { 0x01b1, 0x81e1, 0x01b1, 0x81e1 },
    { 0x8131, 0x82cd, 0x8131, 0x82cd }, { 0x0020, 0x02cb, 0x0020, 0x02cb }, { 0x016b, 0x0330, 0x016b, 0x0330 }, { 0x82a3, 0x835c, 0x82a3, 0x835c },
    { 0x00f0, 0x819d, 0x00f0, 0x819d }, { 0x807a, 0x8105, 0x807a, 0x8105 }, { 0x81b6, 0x0243, 0x81b6, 0x0243 }, { 0x81d0, 0x8237, 0x81d0, 0x8237 },
};
static const uint16_t k_fpvos_hop10[FPVOS_HOP_BITS][4] = {
    { 0x8287, 0x0315, 0x0334, 0x8357 }, { 0x0122, 0x01c5, 0x81f0, 0x0237 }, { 0x8111, 0x8175, 0x02cd, 0x82e7 }, { 0x803a, 0x8058, 0x0064, 0x0080 },
    { 0x017e, 0x81fe, 0x8263, 0x02ec }, { 0x015a, 0x816b, 0x0206, 0x0323 }, { 0x8129, 0x81f7, 0x82b6, 0x0347 }, { 0x8001, 0x001d, 0x0031, 0x00cd },
    { 0x811b, 0x811d, 0x81d0, 0x82e1 }, { 0x00f3, 0x0180, 0x01ac, 0x031b }, { 0x822a, 0x02a0, 0x82b5, 0x834d }, { 0x8006, 0x0020, 0x0087, 0x0093 },
    { 0x01be, 0x025e, 0x8285, 0x833c }, { 0x010c, 0x0195, 0x01ec, 0x834f }, { 0x00e4, 0x01fc, 0x8266, 0x832f }, { 0x001b, 0x003c, 0x004b, 0x8095 },
    { 0x01ca, 0x824d, 0x828a, 0x0307 }, { 0x01bb, 0x0214, 0x02c1, 0x8318 }, { 0x013e, 0x828d, 0x82ed, 0x030f }, { 0x0026, 0x802e, 0x008b, 0x00b2 },
    { 0x80e2, 0x80ee, 0x02dc, 0x8359 }, { 0x80db, 0x0191, 0x0288, 0x82b7 }, { 0x0110, 0x01f4, 0x82d4, 0x0300 }, { 0x001c, 0x0061, 0x80a6, 0x00a8 },
    { 0x811e, 0x01b2, 0x02f9, 0x0333 }, { 0x00d9, 0x812f, 0x820e, 0x02ee }, { 0x8290, 0x829e, 0x02c9, 0x034a }, { 0x8019, 0x0055, 0x008d, 0x80b9 },
    { 0x012b, 0x01f3, 0x02a8, 0x0305 }, { 0x0137, 0x818e, 0x8276, 0x035f }, { 0x8178, 0x0238, 0x82f1, 0x832e }, { 0x0002, 0x004c, 0x806f, 0x80ac },
    { 0x8133, 0x817c, 0x030a, 0x830e }, { 0x0279, 0x02dd, 0x8322, 0x033e }, { 0x8187, 0x827e, 0x02a5, 0x835c }, { 0x8024, 0x0046, 0x005c, 0x80c7 },
    { 0x8113, 0x816f, 0x82c4, 0x8325 }, { 0x0147, 0x0232, 0x8284, 0x02ff }, { 0x8130, 0x81d8, 0x824e, 0x8297 }, { 0x8009, 0x0027, 0x8056, 0x0084 },
    { 0x80e3, 0x812e, 0x81c6, 0x01d3 }, { 0x8184, 0x01fa, 0x821f, 0x8240 }, { 0x811c, 0x014d, 0x016e, 0x02ab }, { 0x0048, 0x80a0, 0x80c8, 0x80cb },
    { 0x8125, 0x8181, 0x81a0, 0x029a }, { 0x0249, 0x829f, 0x02d2, 0x02ea }, { 0x0196, 0x8209, 0x8258, 0x82c2 }, { 0x001f, 0x0033, 0x00c2, 0x00d2 },
    { 0x819c, 0x01cb, 0x025d, 0x8277 }, { 0x81b9, 0x81f1, 0x8221, 0x8255 }, { 0x81b8, 0x82d9, 0x8339, 0x0353 }, { 0x0003, 0x8028, 0x0071, 0x009f },
};
static const uint16_t k_fpvos_hop20[FPVOS_HOP_BITS][4] = {
    { 0x848b, 0x04ee, 0x85d6, 0x0665 }, { 0x0362, 0x03cf, 0x84d9, 0x8651 }, { 0x8493, 0x05d9, 0x066a, 0x8682 }, { 0x8384, 0x83bc, 0x84e7, 0x0605 },
    { 0x0473, 0x84d0, 0x85e4, 0x065f }, { 0x8369, 0x83b6, 0x8491, 0x85ae }, { 0x0443, 0x84e4, 0x0533, 0x857f }, { 0x03a8, 0x0428, 0x847c, 0x84ce },
    { 0x8485, 0x0500, 0x05fa, 0x0632 }, { 0x037f, 0x0422, 0x04f6, 0x85b8 }, { 0x04fd, 0x052b, 0x8581, 0x05bd }, { 0x8363, 0x03d1, 0x8518, 0x8699 },
    { 0x04c0, 0x8578, 0x85bf, 0x868d }, { 0x0376, 0x03aa, 0x0524, 0x05c8 }, { 0x0452, 0x046f, 0x84d1, 0x05a2 }, { 0x83a0, 0x03bd, 0x0438, 0x05ab },
    { 0x84cc, 0x8552, 0x859f, 0x85e9 }, { 0x0375, 0x03ec, 0x046b, 0x865c }, { 0x046e, 0x053e, 0x85c7, 0x066c }, { 0x836b, 0x83da, 0x852d, 0x857b },
    { 0x045e, 0x851a, 0x05cf, 0x8684 }, { 0x8360, 0x8416, 0x0549, 0x861e }, { 0x847a, 0x852c, 0x05f3, 0x061b }, { 0x83a2, 0x03f0, 0x84c1, 0x062f },
    { 0x8459, 0x04b5, 0x8559, 0x05c4 }, { 0x83b2, 0x840d, 0x84b7, 0x0636 }, { 0x84b0, 0x04b3, 0x8587, 0x85f9 }, { 0x83d7, 0x0425, 0x84e3, 0x05f6 },
    { 0x0446, 0x04a6, 0x0502, 0x85ee }, { 0x03d5, 0x8405, 0x8484, 0x84e9 }, { 0x8454, 0x8507, 0x856d, 0x860e }, { 0x8373, 0x838d, 0x8447, 0x861d },
    { 0x0481, 0x84b2, 0x851d, 0x8545 }, { 0x83a4, 0x8420, 0x043d, 0x0522 }, { 0x84ef, 0x0513, 0x053f, 0x8673 }, { 0x83ae, 0x03e6, 0x0450, 0x8596 },
    { 0x0494, 0x0527, 0x85af, 0x0635 }, { 0x83e8, 0x83fd, 0x0477, 0x84eb }, { 0x84c8, 0x0508, 0x0572, 0x0610 }, { 0x8368, 0x83b1, 0x84af, 0x855d },
    { 0x0440, 0x046a, 0x0599, 0x868a }, { 0x03c3, 0x0403, 0x84c5, 0x8689 }, { 0x844b, 0x0474, 0x050a, 0x8631 }, { 0x03a5, 0x0415, 0x044c, 0x8638 },
    { 0x845f, 0x8528, 0x05cc, 0x0681 }, { 0x838a, 0x040a, 0x8486, 0x05a3 }, { 0x849f, 0x0523, 0x05ac, 0x85fd }, { 0x036a, 0x83c9, 0x8515, 0x05da },
    { 0x84aa, 0x0586, 0x05e3, 0x86b6 }, { 0x838c, 0x8402, 0x855b, 0x85db }, { 0x0465, 0x84ca, 0x0585, 0x863e }, { 0x8399, 0x03d0, 0x0468, 0x04f0 },
};

static inline const uint16_t (*fpvos_hop_places(uint32_t mhz))[4] {
    return mhz == 5u ? k_fpvos_hop5 : mhz == 10u ? k_fpvos_hop10 : k_fpvos_hop20;
}

static inline uint32_t fpvos_hop_bit(const uint16_t at[4], const volatile uint32_t *said) {
    int32_t sum = 0;
    for (uint32_t i = 0u; i < FPVOS_HOP_COPIES; i++) {
        const int32_t v = (int16_t)(said[at[i] & 0x7fffu] & 0xffffu);
        sum += at[i] & 0x8000u ? -v : v;
    }
    return sum < 0;
}

/* The command alone: 16 tones */
static inline uint32_t fpvos_hop_command(uint32_t mhz, const volatile uint32_t *said) {
    const uint16_t (*at)[4] = fpvos_hop_places(mhz);
    uint32_t cmd = 0u;
    for (uint32_t i = 0u; i < 4u; i++) cmd |= fpvos_hop_bit(at[8u + i], said) << i;
    return cmd;
}

static inline uint8_t fpvos_hop_crc(uint8_t x) {
    static const uint8_t by[8] = { 0x04, 0x08, 0x10, 0x20, 0x23, 0x25, 0x29, 0x31 };
    uint8_t r = 0u;
    for (uint32_t b = 0u; x < 248u && b < 8u; b++) if (x >> b & 1u) r ^= by[b];
    return r;
}
static inline uint8_t fpvos_hop_check(const uint8_t m[7]) { /* open8030_phy_ctrl_check() */
    uint8_t c = 0u;
    for (uint32_t i = 1u; i < 6u; i++) c = fpvos_hop_crc(c ^ m[i]);
    return fpvos_hop_crc(c ^ (m[6] | 0xf0u));
}

static inline void fpvos_hop_message(uint32_t mhz, const volatile uint32_t *said, uint8_t m[7]) {
    const uint16_t (*at)[4] = fpvos_hop_places(mhz);
    for (uint32_t i = 0u; i < 7u; i++) m[i] = 0u;
    for (uint32_t i = 0u; i < FPVOS_HOP_BITS; i++) m[i >> 3] |= (uint8_t)(fpvos_hop_bit(at[i], said) << (i & 7u));
    if (mhz != 5u || (m[1] & 15u) != FPVOS_HOP_COMMAND) return;
    /* Its length is 3, so the pair of the count's highest bit and the length's lowest is 0, 1 below a count of 16 */
    m[2] = (uint8_t)((m[2] & ~3u) | 2u | (m[1] >> 4 == 0u));
}

/* The channel, MHz, that the air unit goes to, and `*bursts`: how many more it sends here, this one among them. `said`: header symbol 1's
 * row, at 5 MHz symbol 2's behind it. */
static inline int32_t fpvos_hop_read(uint32_t mhz, const volatile uint32_t *said, uint32_t *bursts) {
    uint8_t m[7];
    if (fpvos_hop_command(mhz, said) != FPVOS_HOP_COMMAND) return FPVOS_HOP_NO;
    fpvos_hop_message(mhz, said, m);
    const uint32_t count = m[1] >> 4 | (m[2] & 1u) << 4;
    const uint32_t to = m[5] == 0u ? fpvos_hop_mhz(m[4]) : 0u; /* (byte 6 is no part of it, and can have anything left in it) */
    /* (the first payload byte: 0x20 the frequency goes with it, 0x80 and the lowest four: a change that is not ours to follow) */
    if (m[0] != fpvos_hop_check(m) || m[2] >> 1 != 3u || !count || count > 16u || !(m[3] & 0x20u) || (m[3] & 0x8fu) || !to) return FPVOS_HOP_UNREAD;
    *bursts = count;
    return (int32_t)to;
}

/* A hop is believed once two announcements agree: the same channel at the same time. `at`: when, in ticks that go round at `wrap`;
 * `near`: so many apart are the same time. Returns 1 if it is to be done. */
typedef struct { uint32_t mhz, at; } fpvos_hop_told;
static inline int fpvos_hop_agrees(fpvos_hop_told *t, uint32_t mhz, uint32_t at, uint32_t near, uint32_t wrap) {
    const uint32_t apart = at >= t->at ? at - t->at : at + wrap - t->at;
    const int same = t->mhz == mhz && (apart <= near || wrap - apart <= near);
    t->mhz = mhz;
    t->at = at;
    return same;
}

/* Where to look for an air unit that is no longer heard: it can have gone to another channel without our knowing, or back to where it was,
 * or it began anew, on the first of these. Every other look is at `home`. `may`: a bit for each of k_fpvos_hop_all; 0: stay. */
static const uint16_t k_fpvos_hop_all[4] = { 5839, 5740, 5770, 5805 };
#define FPVOS_HOP_ALL       15u
#define FPVOS_HOP_WAIT_MS   1000u   /* lost for so long before it looks elsewhere */
#define FPVOS_HOP_LOOK_MS   300u    /* the search needs some 20, and a few bursts to try */
typedef struct {
    uint32_t home, now, look, since;    /* MHz, MHz, looks so far, ms */
} fpvos_hop_search;

static inline void fpvos_hop_search_at(fpvos_hop_search *s, uint32_t mhz, uint32_t ms) {
    s->home = s->now = mhz;
    s->look = 0u;
    s->since = ms;
}
/* `was`: the channel before the last hop, 0: none. Returns the MHz to listen on next, 0: stay a while */
static inline uint32_t fpvos_hop_search_next(fpvos_hop_search *s, uint32_t may, uint32_t was, uint32_t ms) {
    if (!may || !s->home || ms - s->since < (s->look ? FPVOS_HOP_LOOK_MS : FPVOS_HOP_WAIT_MS)) return 0u;
    uint32_t to = s->home;
    if (s->look % 2u == 0u) { /* away: first where it was, then one after the other */
        if (s->look == 0u && was && was != s->home) {
            to = was;
        } else {
            for (uint32_t i = 0u, n = s->look / 2u + (was && was != s->home ? 3u : 0u); i < 4u; i++) {
                const uint32_t k = (n + i) % 4u;
                if (!(may >> k & 1u) || k_fpvos_hop_all[k] == s->home) continue;
                to = k_fpvos_hop_all[k];
                break;
            }
        }
    }
    s->look++;
    s->since = ms;
    if (to == s->now) return 0u;
    s->now = to;
    return to;
}

#endif /* FPVOS_HOP_H */
