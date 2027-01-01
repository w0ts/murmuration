/*
 * spoof.h: reports another firmware version to apps while the updater is stopped.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef UPDATE_BLOCK_SPOOF_H
#define UPDATE_BLOCK_SPOOF_H

#include "tg.h"

/* Starts the thread that answers. */
void spoof_init(const tg_host *host);

/* The settings were changed: they are read at once. */
void spoof_changed(void);

/* What the status card says about it, or NULL while it is off. A constant string for each text. */
const char *spoof_detail(void);

#endif
