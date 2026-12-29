// SPDX-License-Identifier: AGPL-3.0-or-later
/* The bars for a signal_db: the same on the reception HUD (view/hud.c) and on the home screen (radio_say.h). */
#ifndef ANALOG_SIGNAL_BARS_H
#define ANALOG_SIGNAL_BARS_H

/* 0 to 4. The picture falls apart from -82 to -88 dB (safety.md) */
static inline int signal_bars(int db) { return db >= -55 ? 4 : db >= -65 ? 3 : db >= -75 ? 2 : db >= -85 ? 1 : 0; }

#endif
