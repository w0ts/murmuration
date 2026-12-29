/*
 * back.h: a recording backwards. A picture needs the ones before it, back to the last key picture: so they are decoded forwards from
 * there, and the last few before what is on the screen are kept and shown from behind. Then the same again for the ones before.
 *
 * The kept ones stay in the decoder's own pictures, without a copy: how many is a matter of memory (out_keeps). When the decoder is
 * too slow to come round in time, only every 2nd, 3rd, ... picture is shown, evenly, at the speed that was asked for.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_BACK_H
#define PLAYER_BACK_H

#include "show.h"

void back_from(show *w, int64_t us, int now_shown, int64_t now);    /* the ones before that time. now_shown 0: the first of them at once */
void back_leave(show *w);
int64_t back_step(show *w, int64_t now);                            /* as show_step */
enum { EVERY_MOST = 60 /* a second of the fastest recordings. With more left out nothing can be made out; then rather later than fewer */ };
int back_every(double shown_s, double group, double decodes_s, int keeps);      /* 1: every picture, 2: every second one, ... */

#endif
