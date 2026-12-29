/* see_through — DJI's camera view and analog (see_through.c). */
#ifndef ANALOG_SEE_THROUGH_H
#define ANALOG_SEE_THROUGH_H

#include "tg.h"

/* After the build check; before it every tap passes */
void see_through_start(const tg_host *host);

enum { SEE_THROUGH_GO = 0, SEE_THROUGH_WAIT, SEE_THROUGH_REFUSE };
/* Entry worker, every round before the service would start: may it start now? The first call with the
 * camera view on turns it off; REFUSE when it stays on. */
int see_through_clear(void);

/* A tap while analog shows its picture: held until the viewer has given the screen up, which goes on receiving (view/camera.h).
 * dir: where the viewer has its status. Without this call such a tap does nothing */
void see_through_share(const char *dir);
/* Entry worker, every round; and the wait between two rounds, which goes on with it while a tap or the way back waits */
void see_through_step(void);
void see_through_wait(int ms);
/* The same, but over as soon as come() says so. It is asked at each change in the directory of `watch` (tg_request_watch; -1: none) */
void see_through_wait_or(int ms, int watch, int (*come)(void));
/* 1: the camera view has the screen, or is on its way there or back */
int see_through_open(void);

#endif
