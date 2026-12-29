/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* DJI's camera view and the receiver, DJI's UI's side (camera_view.c). The same file in Raven and fpvOS */
#ifndef CAMERA_GUARD_H
#define CAMERA_GUARD_H
#include "tg.h"

void camera_view_start(const tg_host *host, const char *run, int (*runs)(void));   /* runs: the receiver's lock is held, from any thread */
void camera_view_step(int on);          /* the worker's rounds */
void camera_view_ready(void);           /* DJI's UI thread runs: a view that was open before it started again can be seen */
int  camera_view_refused(void);         /* a tap was dropped for us in the last 4 s: say so */

#endif
