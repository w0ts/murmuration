/*
 * out.h: the decoder and the screen. Everything here is called by one thread and does not wait; when something has happened
 * a byte comes out of the pipe that out_open was given. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_OUT_H
#define PLAYER_OUT_H

#include <stddef.h>
#include <stdint.h>

#include "source.h"

/* What it takes of the video memory. A 1920 x 1080 picture is 3.3 MB; a smaller recording has small ones, and LARGE that are shown. When the decoder comes to a stop with so few pictures
 * (test plan, row 4), raise PICTURES: 8, then 12, which PC Display and fpvOS use. PLAYER_PICTURES in the environment: for trying */
enum { PICTURES = 6, PICTURES_MIN = 4, PICTURES_MAX = 16, PICTURE_KB = 3400, LARGE = 4 /* enlarged ones: on the screen, next, being made, one to spare */ };
enum { PICTURES_BACK = 12 /* PC Display and fpvOS give the decoder as many */, PICTURES_ITS = 6 /* of them for the decoder and the screen, when it goes backwards */ };
enum { INPUTS = 4, INPUT_BYTES = 1 << 20 };     /* 4 MB: encoded pictures on their way; none may be larger than 1 MB */

int out_pictures(void);                                                 /* after out_open: so many it has got. Never fewer than PICTURES when more were asked for */
void out_take_pictures(int n);                                          /* before the two below: another number than PICTURES */
int out_keeps(void);                                                    /* so many the player may keep to itself, the decoder goes on with the others */
int out_needs_kb(const source *s);                                       /* video memory */
int out_open(const source *s, int wake, const char **why);              /* 0, or -1 and why. out_close either way */
int out_room(void);                                                     /* 1: takes a picture now */
int out_give(const uint8_t *data, size_t len, uint32_t number);         /* 0, or -1 */
int out_ready(uint32_t *number);                                        /* the next decoded picture, and the number it was given with; -1: none */
void out_show(int picture);
void out_drop(int picture);                                             /* it is not shown */
void out_close(void);                                                   /* the screen is free. The decoder is when the process ends */

#endif
