/*
 * arrows.h: Up, Down and Right of the joystick while a receiver's picture has the screen and Home is hidden. Left and Back are
 * core.display's. The receiver's lease (run/display/gui_hide) claims them, so DJI's UI does not see them, except while it shows
 * something of its own that needs them; then they are not ours either. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_ARROWS_H
#define HOME_ARROWS_H

int arrows_wait(int ms);            /* one of TG_UI_UP, _DOWN, _RIGHT, or TG_UI_NONE after at most ms */
void arrows_forget(void);           /* what was pressed meanwhile was for a page of ours */
int arrows_claimed(const char *lease, int code);        /* the lease's line has it among its keys */

#endif
