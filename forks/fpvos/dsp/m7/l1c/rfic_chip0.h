/*
 * rfic_chip0.h: what DJI's firmware left in the first RF chip. Part of rfic.c, which includes it once.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RFIC_CHIP0_H
#define RFIC_CHIP0_H

/* What DJI's firmware left in the first chip, bank 5 | bank 6 << 8: 0x04 and 0x02 in the low bits, at each of 5 channels that were read on one pair
 * of goggles (2026-12-30). Only these two together are taken for DJI's: a chip that was reset already, or does not answer, cannot give them.
 * Otherwise both banks get 0x04. The second chip could not be read there: it stays as it was */
static void rfic_chip0_left(void)
{
    struct rfic_spi_port spi = rfic_init_port(0u);
    uint8_t b5 = 0u, b6 = 0u;
    g_chip0_41 = 0u;
    if (!rfic_spi_write(&spi, 0x7cu, 0x05u) || !rfic_spi_read(&spi, 0x41u, &b5) || !rfic_spi_write(&spi, 0x7cu, 0x06u) ||
        !rfic_spi_read(&spi, 0x41u, &b6) || !rfic_spi_write(&spi, 0x7cu, 0x00u)) return;
    g_chip0_41 = FPVOS_L1C_CHIP0_READ | (uint32_t)b5 | (uint32_t)b6 << 8;
    if ((b5 & 7u) == 4u && (b6 & 7u) == 2u) g_chip0_41 |= FPVOS_L1C_CHIP0_AS_DJI;
}

#endif
