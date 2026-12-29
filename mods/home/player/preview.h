/*
 * preview.h: a small picture of a recording, for the list: home_player --picture <recording> <picture>. The goggles' hardware
 * decoder is not touched: DJI's firmware has libavcodec, which decodes one picture on the processor. The file, all little endian:
 *   "TGP1", width, height (2 bytes each), then width x height pixels of 2 bytes, RGB565. 0 x 0: there is no picture to be had, do not ask again
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_PREVIEW_H
#define PLAYER_PREVIEW_H

#include <stdint.h>

enum { PREVIEW_W = 328, PREVIEW_H = 185 };      /* at most, for 16:9 it is 328 x 184; the picture's shape stays */
enum { PREVIEW_MADE, PREVIEW_NONE /* 0 x 0 was written */, PREVIEW_NEVER /* not on these goggles */, PREVIEW_NOT_NOW };    /* what the program ends with */

int preview_make(const char *video, const char *picture);

/* soft.c: DJI's libavcodec, and only the very file it was written for (soft_known.c) */
int soft_known(const char *path);                                               /* 1, or 0 and stderr says why */
typedef struct { const uint8_t *y, *u, *v; int stride, stride_uv, w, h, full; } soft_picture;    /* full: 0 to 255, not 16 to 235 */
int soft_open(int codec);                                                       /* 1, or 0: there is none */
int soft_decode(const uint8_t *data, int n, soft_picture *out);                 /* a key picture, with its sets. Good until the next call. 1, or 0 */

#endif
