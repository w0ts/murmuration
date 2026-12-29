/* screen.h: the screen, borrowed from DJI's UI through core.display: a locked file, so the kernel gives it back however this
 * program ends. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef PLAYER_SCREEN_H
#define PLAYER_SCREEN_H

int screen_take(const char **why);       /* 0, or -1: somebody else has it, or core.display does not answer */
void screen_give_back(void);

#endif
