/*
 * status.h: what the running receiver says about its picture, run/radio/status (TODO.md, section 1).
 *
 *   source=analog  channel=R5  mhz=5806  video=0|1  signal=0..4     a line each; the last one may be missing
 *   armed=0|1    its aircraft. Only from a receiver that knows, and only while it does
 *   at=<ms>      when it said so, CLOCK_MONOTONIC. Every 2 s, also when nothing changes: an old word is none
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_STATUS_H
#define HOME_STATUS_H

#define STATUS_FILE "run/radio/status"
#define STATUS_BARS 4

typedef struct { char source[16], channel[8]; int mhz, video, signal, armed; long long at; } rx_status;    /* video, signal, armed: -1 when it does not say */

rx_status status_parse(const char *text);
/* Is it about this receiver on this channel? A file left behind by another one is not. */
int status_is(const rx_status *s, const char *source, const char *channel);

/* What DJI's own link has, run/radio/dji (preload/dji.c). linked, armed, lost, signal: -1 when nothing says it */
#define DJI_FILE "run/radio/dji"
/* losses: the last number that a loss got; it only grows until the goggles are switched off */
typedef struct { int linked, armed, lost, losses, signal, pid; char aircraft[24]; } dji_status;
dji_status dji_parse(const char *text, const char *boot);

#endif
