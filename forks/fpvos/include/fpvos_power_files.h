/*
 * fpvos_power_files.h: the files of power and bandwidth, link/ in fpvOS's data folder. Only the session uses this.
 *
 *   link/power-<air unit>   one for each air unit somebody chose a power for. Damaged, empty or not to be read: 25 mW
 *   link/width              the bandwidth. Damaged, empty, missing: 10 MHz
 *   link/lost               the folder was made anew after a loss: a unit without a file has 25 mW, whatever FPVOS_HELD_NOBODY_MW says
 *   link-taken              what older versions had was taken over: never again, also when link/ is lost
 *
 * The files of older versions (power, unit, unit-*, the page) are only read.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_FILES_H
#define FPVOS_POWER_FILES_H

#include "fpvos_power_held.h"

/* Before the first receiver: takes over what older versions had, once, or looks whether one of them ran in between. 0, or -1: the files cannot be
 * used, so 25 mW and 10 MHz, and nothing is saved */
int fpvos_files_begin(void);

/* What counts for this air unit. 1: its file says so, 0: it has none (h is what counts without), -1: its file is damaged (25 mW) */
int fpvos_files_unit(const uint8_t air[4], fpvos_held *h);
int fpvos_files_width(fpvos_held *h);

/* air NULL: the bandwidth. *disk: what the file is known to have, 0: nothing that counts for more than the least, -1: not known. Unless the new
 * value is higher, the old file is emptied first, so that an end at any moment never leaves the higher one. 0: saved, also if the goggles are
 * switched off now */
int fpvos_files_store(const uint8_t *air, const fpvos_held *h, int *disk);

#endif /* FPVOS_POWER_FILES_H */
