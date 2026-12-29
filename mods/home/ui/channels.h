/*
 * channels.h: the video systems and their channels, as the four receiver mods know them (analog/bands.h,
 * raven/src/analog_conf.h, fpvos/include/fpvos_channels.h, open_ofdm/src). Only what the radio reaches: 5470-5969 MHz.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_CHANNELS_H
#define HOME_CHANNELS_H

enum { SRC_DJI, SRC_ANALOG, SRC_FPVOS, SRC_HDZERO, SRC_COUNT };

typedef struct { const char *label; int mhz; } channel;     /* label NULL: the next row of the grid */

typedef struct {
    const char *id;             /* in run/radio/want; DJI's is "none" */
    const char *name, *help;
    const channel *ch;
    int nch;
    const char *usual;          /* the channel of a new aircraft */
    int rotor;                  /* of the drawing */
} source;

extern const source SOURCES[SRC_COUNT];

#define ENGINE_RAVEN "raven"        /* the other program that receives analog video; the user sees one Analog */

int source_of(const char *id);                          /* -1: none of ours */
int channel_mhz(int src, const char *label);            /* 0: not in its list */

#endif
