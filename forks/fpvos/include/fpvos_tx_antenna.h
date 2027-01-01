/*
 * fpvos_tx_antenna.h: the antenna that a transmit program sends on, read from the program itself. Part of fpvos_tx_sched.h.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_TX_ANTENNA_H
#define FPVOS_TX_ANTENNA_H

#include <stdint.h>

/* Goggles 3: where the program sends. Whenever a front end is in any state but receiving or off, the switch (0x2a) must have been set by this program,
 * and to the antenna that the power was solved for: ant[0] on chain 0 (0 or 2), ant[1] on chain 1 (1 or 3). A chain that is not in tx_cm stays quiet. */
static inline int fpvos_sched_desc_ant_match(const uint32_t *desc, uint32_t n, uint32_t tx_cm, const uint8_t ant[2]) {
    uint32_t bank2 = 0u, set = 0u, on = 0u;
    if (!desc || n > 32u) return 0;
    for (uint32_t i = 0u; i < n; i++) {
        const uint32_t op = desc[i] >> 24, val = (desc[i] >> 16) & 0xffu;
        if (op == 0x2au) bank2 = val, set = 1u;
        if (op == 0x21u) set = 0u; /* the receiver's way to the same switch */
        if (op == 0x29u) {
            on = 0u;
            for (uint32_t ch = 0u; ch < 2u; ch++) {
                const uint32_t fem = (val >> (2u + 3u * ch)) & 7u;
                if (fem != 0u && fem != 2u && fem != 6u) on |= 1u << ch;
            }
        }
        if ((on & ~tx_cm) || (on && !set)) return 0;
        for (uint32_t ch = 0u; ch < 2u; ch++) if (((on >> ch) & 1u) && ant[ch] != ch + 2u * ((bank2 >> ch) & 1u)) return 0;
    }
    return 1;
}

#endif
