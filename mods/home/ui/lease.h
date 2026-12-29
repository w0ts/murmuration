/*
 * lease.h: run/display/gui_hide, which a program holds while its picture has the screen (AirPlay, PC display, a receiver).
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_LEASE_H
#define HOME_LEASE_H

#include <stddef.h>

int lock_is_held(const char *name);     /* a file of tinkerglass's run folder; one that a dead program left is not held */
int lease_is_held(void);
int lease_read(char *line, size_t cap); /* 0: nothing there */

#endif
