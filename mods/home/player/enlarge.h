/*
 * enlarge.h: a picture smaller than the display to as large as fits, by the goggles' 2D engine (/dev/dji_c2d). The display shows
 * pictures as they are. The engine's parameters are as fpvOS (fpvos_enlarge.c) has them, where 1280 x 720 to 1920 x 1080 runs on
 * the goggles in 2.4 ms; other sizes have not been tried there. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_ENLARGE_H
#define PLAYER_ENLARGE_H

typedef struct { int w, h; } fit;

/* How large it is shown. wide:high is the shape of one of its pixels, 0: square. The same size: nothing is to be done */
fit enlarge_fit(int w, int h, int wide, int high);
int enlarge_open(void);                         /* DJI's library is loaded. 1; 0: there is no engine */
int enlarge_picture(void *to, void *from, int w, int h);        /* onto the whole of `to`, w x h. Waits until it is done. 1; 0: it fails, do not ask again */

#endif
