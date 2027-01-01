/*
 * rec_times.h — DJI's files of a session's recordings get the time they really took (rec_times.c).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_REC_TIMES_H
#define FPVOS_REC_TIMES_H

#include <stdint.h>

#include "tg.h"

/* `state`: the recorder's, media_rec_record_status_e; called from a thread of ours */
void rec_times_start(const tg_host *host, int (*state)(void));
/* Any thread, no file is touched here: a start of ours was accepted, asked for at t0 (CLOCK_MONOTONIC, ns), and a stop was */
void rec_times_began(int64_t t0);
void rec_times_stopped(void);

/* How long a frame of a recording lasts that took `wall` s and has `frames` of them, and what its holes (`holes` of the
 * frames, hole_s together) are to be multiplied by. 0: its times are to stay. */
double rec_times_period(double wall, uint32_t frames, uint32_t holes, double hole_s, double *hole);

#endif
