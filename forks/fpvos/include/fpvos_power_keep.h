/*
 * fpvos_power_keep.h: the session holds power and bandwidth: it takes the choices, hands them to its receiver, and has them stored.
 *
 * The receiver gets two words in shared memory: one it can only read (fpvos_held_word), and one of its own (the air unit it is linked to). A choice
 * is handed over first and stored after that, by a thread that does nothing else: nothing is ever handed over after a store, so a slow one
 * cannot bring an older value back.
 *
 * All of it is called by the session's main thread, which also forks the receiver.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_KEEP_H
#define FPVOS_POWER_KEEP_H

#include "fpvos_power_held.h"

/* Before the first receiver: the files, the two words, the socket. It goes on without what fails: then 25 mW, 10 MHz, nobody can choose */
void fpvos_keep_begin(void);

/* Instead of a sleep of so long: serves whoever asks, and looks which air unit is linked */
void fpvos_keep_turn(int ms);

/* Before a receiver is started: the last one's link is over. The text for its arguments, "--held=3,4"; "" if there are no words */
const char *fpvos_keep_child(void);
/* In the forked child, before the exec: only it keeps the two */
void fpvos_keep_in_child(void);

/* What is still to be stored gets so long */
void fpvos_keep_end(int ms);

/* ---- the receiver's side ---- */

typedef struct {
    const volatile uint64_t *held; /* NULL: no session gave any */
    volatile uint64_t       *linked;
} fpvos_keep_words;

int fpvos_keep_open(fpvos_keep_words *w, const char *arg);
fpvos_held_word fpvos_keep_held(const fpvos_keep_words *w);
/* air NULL: not linked */
void fpvos_keep_linked(const fpvos_keep_words *w, const uint8_t *air);

#endif /* FPVOS_POWER_KEEP_H */
