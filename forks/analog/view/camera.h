// SPDX-License-Identifier: AGPL-3.0-or-later
/* camera.c: DJI's camera view (a double tap) while our picture runs. camera_view.h has the files between DJI's UI (../see_through.c)
 * and us. A small thread reads what the UI asks and answers; the panel is given and taken by the pacing thread (view.c). */
#ifndef ANALOG_CAMERA_H
#define ANALOG_CAMERA_H
/* status: the status file, the others are beside it. Before screen_open(): the view may be open when we start */
void camera_start(const char *status);
void camera_stop(void);
/* Any thread. What the view wants: its number, or 0: the screen is ours */
int  camera_wants(void);
/* The answer: that number once the screen is DJI's, -number if it cannot be, 0 while it is ours */
void camera_is(int answer);
int  camera_answer(void);

/* At the start: a view that is open for so long is not closed by anybody. DJI's own closing took 1 s, a tap 8 s at the most */
#define CAMERA_WAIT_MS 14000
/* Every look. since: 0 at first. 1: that is too long */
static inline int camera_covers(long long *since, int lent, long long now_ms) {
    if (!lent) *since = 0;
    else if (!*since) *since = now_ms;
    return lent && now_ms - *since >= CAMERA_WAIT_MS;
}
#endif
