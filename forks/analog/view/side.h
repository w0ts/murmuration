/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side.h: the Goggles 3's two radio chips on channels of our own choice. Shared by the hook, the goggles and the tests; integers only.
 *
 * A chip has two antennas: chip 0 has 0 and 1 and only receives; chip 1 has 2 and 3, and the transmitter hangs on it. A channel is
 * SIDE_REGS registers over the chip's serial bus. Only those and the two gain registers may ever be written; what switches the
 * transmitter on (SIDE_TX) is not among them.
 *
 * The registers' meaning, the band's table and the order with its waits are fpvOS's (include/fpvos_l1c_lite.h, MIT;
 * dsp/m7/l1c/rfic.c). Nothing here has been on the goggles yet.
 *
 * TG_SCAN_DIRECT  1: the search for channels can tune the chips directly, not through DJI's search (setting scan_direct: 1 all four
 *                 antennas together, 2 each chip on a channel of its own)
 * TG_SCAN_BESIDE  1: while a picture is shown, chip 0 can listen on other channels (setting scan_beside; the hook, its second core and
 *                 the goggles must be built with the same)
 * TG_SIDE_BUILD   the second build of the program and of the radio's images (mod.json): both, on the Goggles 3 only. side_switch.h
 *                 says when it runs
 */
#ifndef TG_ANALOG_SIDE_H
#define TG_ANALOG_SIDE_H
#ifndef IQP_NO_STDINT
#include <stdint.h>
#endif

#ifndef SIDE_FN                 /* the hook has little room */
#define SIDE_FN static inline
#endif
#ifdef TG_SIDE_BUILD
#include "../gen/tg_analog_contract.h"
#if TG_TUNE_LAYOUT == 1
#define TG_SCAN_DIRECT 1
#define TG_SCAN_BESIDE 1
#endif
#endif
#ifndef TG_SCAN_DIRECT
#define TG_SCAN_DIRECT 0
#endif
#ifndef TG_SCAN_BESIDE
#define TG_SCAN_BESIDE 0
#endif

/* page << 8 | register, in the order they are written: the coarse part, the synthesizer, the input filters. The first two start it */
#define SIDE_REGS   18
#define SIDE_GAINS  2
#define SIDE_LIST { 0x000, 0x001, 0x146, 0x140, 0x007, 0x006, 0x005, 0x004, 0x741, 0x747, 0x441, 0x447, 0x541, 0x547, 0x641, 0x647, 0x945, 0x245, \
                    0x025, 0x02d }
/* What switches a transmitter on, in page 0 (rfic.c, rfic_cold_init: strictly 0 at rest). All four of both chips must be 0; one that is not is set to 0 */
#define SIDE_TXS    4
#define SIDE_TX { 0x08, 0x10, 0x38, 0x40 }
/* 0x40 is also a channel's register, in page 1. A chip that missed the word for page 1 would take it in page 0. So a page is asked for
 * SIDE_AGAIN times, and nothing is written in page 1 before the chip was seen to be there. Read on the goggles (2026-12-30): page 1 has
 * 8x in 0x46 and 05 to 09 in 0x40; page 0 has 00 in SIDE_TX and SIDE_MARK_IS in SIDE_MARK, in both chips */
#define SIDE_AGAIN   3u
#define SIDE_MARK    0x01u
#define SIDE_MARK_IS 0xddu

/* A list for the hook: words for the bus (register << 8 | value; the page register 0x7c among them), or a wait of so many 1/8 ms */
#define SIDE_WAIT(n)  (0xff00u | (n))
#define SIDE_PAGE(p)  (0x7c00u | (p))
#define SIDE_WORDS  44              /* of one list at most */
struct iqp_side {                   /* behind each request of a stream */
    uint32_t id;                    /* 0: chip 0 belongs to the picture. SIDE_LOOK: tell its registers. Else the channel `to` is */
    uint16_t n_to, n_home;
    uint16_t to[SIDE_WORDS], home[SIDE_WORDS];
};
#define SIDE_LOOK   0xffffffffu
struct iqp_side_told {              /* at the end of each answer */
    uint32_t id;                    /* what the numbers are of; 0: none */
    uint32_t state;                 /* SIDE_*; bits 8 to 15: how often the chip did not answer; SIDE_TX_SET, SIDE_TX_DOUBT */
    uint32_t sum[2], n;             /* the meters of antennas 0 and 1, a 16th of each millisecond's */
    uint32_t most;                  /* the longest that one piece had to wait for a chip, in the core's cycles */
    uint8_t  reg[SIDE_REGS + SIDE_GAINS];   /* for SIDE_LOOK */
};
enum { SIDE_HOME, SIDE_MUTE, SIDE_GOES, SIDE_THERE, SIDE_BACK };
#define SIDE_LOSSES(state) ((state) >> 8 & 0xffu)
#define SIDE_TX_SET   (1u << 16)      /* a register of SIDE_TX was not 0 and was set to 0: no scan any more */
#define SIDE_TX_DOUBT  (1u << 17)      /* and is not known to be 0 now */
#define SIDE_LOST   3u              /* so often no answer: the hook leaves chip 0 alone, and its antennas out of the picture */

/* 1: nothing but what may be written, and at the end page 0 and a wait: with it the transmitters are looked at */
static const uint16_t side_list[SIDE_REGS + SIDE_GAINS] = SIDE_LIST;
SIDE_FN int side_allowed(const uint16_t *w, uint32_t n)
{
    uint32_t page = 0xffu;
    if (!n || n > SIDE_WORDS || w[n - 1u] < 0xff00u) return 0;
    for (; n; n--, w++) {
        const uint32_t reg = *w >> 8, v = *w & 0xffu;
        uint32_t i = 0u;
        if (reg == 0xffu) continue;
        if (reg == 0x7cu) { page = v; continue; }
        while (i < SIDE_REGS + SIDE_GAINS && side_list[i] != (page << 8 | reg)) i++;
        if (i == SIDE_REGS + SIDE_GAINS) return 0;
    }
    return page == 0u;
}
#endif
