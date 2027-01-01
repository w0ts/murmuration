/*
 * fpvos_tx_desc_test.c — the words of a transmit descriptor that differ between the goggles. The N3's are the ones it
 * has been run with, the Goggles 3's the ones its power solver patches. Compiled once for each, with -DN3 for the N3.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <assert.h>
#include <stdio.h>

#include "tg_fpvos_contract.h"
#ifdef N3 /* the checked-in header is the Goggles 3's */
#undef TG_S2DSP_BOARD_N3
#define TG_S2DSP_BOARD_N3 1
#define NAME "N3"
#else
#define NAME "Goggles 3"
#endif
#include "../service/ar8030_tx.c"

int main(void) {
    static const struct { int word; uint32_t g3, n3; } want[] = {
        { 17, 0x98000000u, 0x80000008u },
        { 18, 0u,          0u },
        { 19, 0x1fba0000u, 0x10000000u },
        { 20, 0x10100101u, 0u },
        { 21, 0x202029ffu, 0x0007a9ffu },
        { 22, 0x8007fc00u, 0x8007fc00u },
        { 23, 0u,          0u },
        { 24, 0x028ffc00u, 0x028ffc00u },
        { 25, 0x0007fc00u, 0x1ff00000u },
        { 26, 0x30000800u, 0x30000800u },
        { 27, 0u,          0u },
    };
    uint32_t desc[AR8030_S2_TXDFE_DESC_WORDS];
    assert(ar8030_s2_build_txdfe_desc(AR8030_S2_TXDFE_DMA_BASE, 1024u, 0x60u, desc) == 0);
    for (unsigned i = 0; i < sizeof want / sizeof want[0]; i++)
        assert(desc[want[i].word] == (TG_S2DSP_BOARD_N3 ? want[i].n3 : want[i].g3));
    printf("fpvos_tx_desc_test (%s): OK\n", NAME);
    return 0;
}
