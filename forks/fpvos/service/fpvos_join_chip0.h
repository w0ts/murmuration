/*
 * fpvos_join_chip0.h: how the first RF chip is tuned (dsp/m7/l1c/rfic_chip0.h). Part of fpvos_join.c, which includes it once.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_JOIN_CHIP0_H
#define FPVOS_JOIN_CHIP0_H

/* How the first RF chip is tuned, for the log; the bench may have it the other way (FPVOS_CHIP0=dji, authors), to compare */
static void join_chip0(void) {
    const uint32_t at = (uint32_t)(TG_S2DSP_L1C_DTCM_GLOBAL + offsetof(struct fpvos_l1c_mbox, chip0_41));
    const char *as = getenv("FPVOS_CHIP0");
    uint32_t v = 0u;
    if (s2_bridge_read_shm(at, &v, sizeof v, 1000) != 0) return;
    if (as) {
        v = !strcmp(as, "dji") ? v | FPVOS_L1C_CHIP0_AS_DJI : v & ~FPVOS_L1C_CHIP0_AS_DJI;
        if (s2_bridge_write_shm(at, &v, sizeof v, 1000) != 0) printf("join: first RF chip: it does not take that\n");
    }
    printf("join: first RF chip: DJI left %s0x%02x 0x%02x; tuned %s%s\n", (v & FPVOS_L1C_CHIP0_READ) ? "" : "nothing to read, ", v & 0xffu, v >> 8 & 0xffu,
           (v & FPVOS_L1C_CHIP0_AS_DJI) ? "as DJI does" : "as before", as ? " (FPVOS_CHIP0)" : "");
}

#endif
