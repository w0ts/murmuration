// SPDX-License-Identifier: AGPL-3.0-or-later
/* service.c: looks after the radio from the moment it leaves O4 until it is back there.
 *
 * Takes the commands from analog.cmd (README.md), loads the hook when the first one needs it, and runs
 * the picture or a scan as a child process. A child that dies or hangs is started again, the second
 * time with a fresh radio, as is a 10 MHz stream after a 20 MHz one and a search after one that got no
 * samples; when that does not help, and on every way out, the radio is restarted
 * stock. The file `radio` says that it is ours: if the service itself is killed, entry.c finds the
 * file without a service and starts another one. */
#ifndef ANALOG_SERVICE_H
#define ANALOG_SERVICE_H

#define SERVICE_LOCK  "service.lock"    /* held while a service runs */
#define VIEW_RESTART  3                 /* the picture's exit code for "start me again": a setting changed */
#define VIEW_PLAIN    6                 /* two antennas are out of the picture: load the radio anew, with the usual program */
#define VIEW_COVERED  5                 /* DJI's camera view keeps the screen: starting again would not help */
#define VIEW_SEEN_ENV "ANALOG_SEEN"     /* set for the picture once one was on the screen: somebody may fly by it, so behind a camera
                                         * view that the User has opened it waits for as long as that takes, and the radio stays */
#define SERVICE_RADIO "radio"           /* the boot in which the radio was taken */
#define SERVICE_LIST  "list.lock"       /* held by the channel list while it is open: it needs the plane
                                         * the picture is on, so the picture makes room */

int service(const char *dir, const char *now_dir, const char *self, const char *hook, volatile int *stop);
#endif
