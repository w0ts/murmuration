/*
 * fpvos_tx_lock.h: whether this build may transmit at all. 1: no reply and no other burst is sent, whatever a setting, an option or another
 * program asks for. Test tones inside the chip stay, with the power amplifiers off: the calibration of tx-safe audit and tx-safe cal, and the
 * radio core's own at its start. What of them leaks out of the goggles was never measured.
 *
 * It stays 1 until part B of the heat bench has passed with this very radio code. One line for all of it:
 *   - the radio core: fpvos_tx_pwr_solve() refuses every power, and the core sends nothing without one (dsp/m7/l1c/txdfe.c)
 *   - the service: a session does not start, and join and tx-cal refuse --live-tx
 * Listening goes on: the look for the paired air unit, tx-safe heat, join without --live-tx.
 *
 * FPVOS_TX_LOCK_MARK is in fpvos_view and in the radio core's image, so that a built package shows it: whoever packs or loads it can refuse one
 * without "closed".
 *
 * test/fpvos_tx_lock_test.c proves it and fails when the 1 is gone. Tests of what is sent build with -DFPVOS_TX_LOCKED=0; mod.json may not.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_TX_LOCK_H
#define FPVOS_TX_LOCK_H

#ifndef FPVOS_TX_LOCKED
#define FPVOS_TX_LOCKED 1
#endif

#if FPVOS_TX_LOCKED
#define FPVOS_TX_LOCK_MARK "fpvos-tx-lock 1 closed"
#else
#define FPVOS_TX_LOCK_MARK "fpvos-tx-lock 1 open"
#endif

#define FPVOS_TX_LOCKED_WHY "Transmitter locked" /* in Home, for the pilot */

#endif /* FPVOS_TX_LOCK_H */
