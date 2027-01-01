/*
 * What the rescue menu tells tgd: single bytes on descriptor RESCUE_FD, a pipe tgd opens for it. No
 * file is involved, so it works on a full or read-only disk. tgd watches both ends: a menu that
 * goes silent or away brings DJI's UI back.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RESCUE_H
#define RESCUE_H

#define RESCUE_WHY_FAILED "failed"  /* --why: the last starts failed */
#define RESCUE_WHY_BACK   "back"    /* Back at power-on */
#define RESCUE_WHY_ASKED  "asked"   /* the home screen asked for it (tgd rescue) */

#define RESCUE_WHY_OWED   "owed"    /* only a bar over DJI's UI, that its recorder is still changed */

#define RESCUE_WHY_MODULE "module"  /* only a bar over the screen, that --part does not run; nobody reads the reports */

#define RESCUE_FD 3
#define RESCUE_BEAT_MS 1000        /* at least one byte this often; tgd's limit is limits.rescue_stall_ms */

#define RESCUE_SHOWN    'r'        /* the first picture is on the screen */
#define RESCUE_ALIVE    '.'
#define RESCUE_PRESSED  'k'        /* the joystick was used: someone sees the menu */
/* choices; the menu stays up until tgd ends it */
#define RESCUE_AGAIN    'a'        /* restart, normal start */
#define RESCUE_PREVIOUS 'v'        /* back to the version before, restart */
#define RESCUE_ALONE    'b'        /* restart, without the modules until others are chosen */
#define RESCUE_DJI      'd'        /* DJI mode: DJI's UI for this boot, nothing of ours */
#define RESCUE_LEAVE    'x'        /* the same, by holding Back */

#endif
