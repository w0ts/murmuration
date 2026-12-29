/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* plane.h: take a crop off the display's video plane that a dead process left there. */
#ifndef RVW_PLANE_H
#define RVW_PLANE_H

#include <stddef.h>

/* Takes the free video plane of each eye for a moment, sets its crop off and gives it back. Never waits for a plane: one
 * that somebody holds is a failure. may(): asked right before each plane is taken, 0: not now. For a process of its own that is
 * killed when it hangs: its end frees the plane (main.c). 0: off for the main picture (and for the second eye where there is one). `why`: for the log */
int plane_crop_off(int (*may)(void), char *why, size_t cap);

#endif
