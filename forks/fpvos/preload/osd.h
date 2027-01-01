/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef FPVOS_PRELOAD_OSD_H
#define FPVOS_PRELOAD_OSD_H

#include "fpvos_front.h"
#include "tg.h"

/* osd_feed.c: takes the screens of fpvos_view and hands them to DJI's overlay, on a thread of its own */
void osd_feed_start(const tg_host *host);

/* stock_osd.c: DJI's UI while it shows over our picture. Call set() about four times a second, also for a while
 * after the end; layout() is the overlay's canvas setting (TG_OSD_UI_LAYOUT_HD: 53x20), 0 until it is known. */
int  stock_osd_start(const tg_host *host);
void stock_osd_set(int on);
int  stock_osd_settled(void);
int  stock_osd_layout(void);
/* The link in DJI's own bitrate and signal elements, from any thread; they are shown from the first call on. */
void stock_osd_link(int kbps, int quality);

/* A message of ours in DJI's box for some seconds while a session or the OSD is on (feed thread): FPVOS_AIR_SAY_* and its
 * value. One of DJI's own goes first. */
enum { STOCK_OSD_SAY_CAMERA = 0x100 }; /* beside those: no camera view now */
void stock_osd_say(int what, int value);

/* Look for an armed O4 aircraft (after start; about twice a second), and whether there was one: connected with its motors
 * on, or it was when its link went less than 10 s ago. Always 0 when this UI does not tell. */
void stock_osd_watch(void);
int  stock_osd_flying(void);

/* The same for a whole session, with an OSD or without (guard thread, every round), and whether one runs (any thread). */
void stock_osd_session(int on);
int  stock_osd_in_session(void);
/* The session's HUD has a value for the goggles' battery (guard thread) */
void stock_osd_battery(int ours);
/* What another program shows in place of DJI's signs, on core.display's overlay (guard thread) */
void stock_osd_front(const fpvos_front *f);

/* record.c: the goggles' recorder during a session. step(): every round. armed(): FPVOS_ARMED_* (fpvos_rec.h), any thread */
void record_start(const tg_host *host);
void record_armed(int armed);
int  record_runs(void);
/* another program starts and ends recordings (include/fpvos_front.h); one of ours that runs is ended here all the same (guard thread) */
void record_front(int takes);
void record_step(int on);
/* the fpvOS HUD is drawn, which has a REC of its own (any thread) */
int  record_in_hud(void);
int  record_only(void);    /* DJI's screen is up for its REC sign alone */

/* beep.c: DJI's buzzer. play(): an FPVOS_TONE_* (fpvos_beep.h), from any thread; does not wait */
void beep_start(const tg_host *host);
void beep_play(int tone);

/* clip_poll.c: DJI's question for the last background clip, answered from memory during a session */
void clip_poll_start(const tg_host *host);
void *clip_recorder_handle(void); /* NULL until DJI has asked it something */

/* aircraft.c: the FPVOS row in Select Aircraft */
void aircraft_start(const tg_host *host);

/* guard.c */
void guard_start(const tg_host *host);

#endif
