/*
 * sps.h: how large a picture is, from the video itself (its sequence parameter set): H.264 7.3.2.1.1, H.265 7.3.2.2.
 * The decoder writes that much, whatever the file's index says. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_SPS_H
#define PLAYER_SPS_H

#include <stddef.h>
#include <stdint.h>

typedef struct { int w, h, coded_w, coded_h; } sps;     /* shown, and stored with what is cut off at the edges */

int sps_is(int codec, const uint8_t *part, size_t n);               /* a part of a picture's data, without start code: is it a set? */
int sps_read(int codec, const uint8_t *part, size_t n, sps *out);   /* 1; 0: broken, or not 8 bit 4:2:0 (then coded_w is set) */

#endif
