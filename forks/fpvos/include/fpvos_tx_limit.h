/*
 * fpvos_tx_limit.h — The most that this build ever transmits, whatever a setting, an option or the region's table says.
 *
 * Only fpvos_tx_pwr_solve() (fpvos_tx_pwr.h) looks at it. It runs in the radio core for every burst's power, and the core
 * sends nothing that it refused. Another build gives its own numbers here or with -D, all three together.
 *
 * Antenna 2 with one amplifier: with +12.5 dBm there the heat was measured. Not more without a measurement.
 * And +10.5 dBm, for where the 25 mW (14 dBm) are e.i.r.p.: DJI's table and the solver give what goes into the antenna, and nothing takes the
 * antenna's gain off. It is taken to have 3.5 dBi (fpvos_join_defaults.h); not measured.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_TX_LIMIT_H
#define FPVOS_TX_LIMIT_H

#if defined(FPVOS_TX_LIMIT_HDB)
#elif defined(S2_BOARD_N3) || (defined(TG_S2DSP_BOARD_N3) && TG_S2DSP_BOARD_N3) /* as its authors have it: nothing was measured there */
#define FPVOS_TX_LIMIT_HDB  62
#define FPVOS_TX_LIMIT_ANTS 0xfu
#define FPVOS_TX_LIMIT_2TX  1
#else
#define FPVOS_TX_LIMIT_HDB  21   /* 0.5 dBm steps: +10.5 dBm */
#define FPVOS_TX_LIMIT_ANTS 0x4u /* bit per antenna 0..3 */
#define FPVOS_TX_LIMIT_2TX  0    /* 1: both amplifiers at once */
#endif

/* All that is about the amplifier's gain. What is played into it is a level of its own: the power was solved, and the heat measured, for a reply's,
 * rms 500 (docs/tx_power_and_cal.md). The programs on the goggles take nothing louder */
#if defined(S2_BOARD_N3) || (defined(TG_S2DSP_BOARD_N3) && TG_S2DSP_BOARD_N3)
#define FPVOS_TX_LIMIT_RMS  2000
#else
#define FPVOS_TX_LIMIT_RMS  500
#endif

#endif
