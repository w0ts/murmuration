// SPDX-License-Identifier: AGPL-3.0-or-later
/* Whether an aircraft may be in the air, by what Home and the receivers write below tinkerglass' data folder. What cannot
 * be read is never taken for "none" */
#ifndef BACKPACK_AIR_H
#define BACKPACK_AIR_H

void air_start(const char *run);        /* the mod's run directory: run/backpack */

/* 1: DJI's link has no aircraft, and lost none that may still fly. Else 0, and why in a few words for Home. Asked while
 * listening too: nothing is sent beside a DJI aircraft */
int air_dji_clear(const char **why);

/* 1: that, no receiver runs and none says that its aircraft is armed: the Wi-Fi driver may be changed */
int air_ground(const char **why);
/* The same while it listens: "not known" counts from the second look in a row, as DJI's software may just be starting anew.
 * unknown: the caller's own, 0 at first */
int air_still_clear(int *unknown, const char **why);
int air_may_send(void);                 /* for radio_may_send */
int air_may_change(void);               /* the same, for radio_may_change */
#endif
