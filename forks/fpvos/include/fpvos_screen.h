/*
 * fpvos_screen.h — who has the screen during a session. Another program asks for it by holding a lock (flock, LOCK_EX) on a file in run/fpvos, so that
 * a crash gives it back:
 *
 *   away   DJI's own UI needs the plane, for its camera view: our GUI lease stays, and keeps the back button from that UI. Who asks reads it
 *   lend   the program shows a video: plane, lease and decoders are its own. Only while the aircraft is known to be
 *          disarmed (fpvos_disarmed.h), else the screen is not given, or taken back
 *
 * and reads the answer in run/fpvos/screen: "away" or "lent": it has the screen. "kept": it does not, or not any more, and has to let go. No file: not
 * answered yet, or the screen is ours and nobody asks. One asking gets one answer: after "kept" it has to let go and ask again. A number that is
 * in the locked file is repeated behind the answer ("away 17"), so that one asking after another is not taken for it.
 * Who has the screen lets go only when its plane, its lease and its decoder are closed.
 * (We look at the lock with LOCK_SH, so LOCK_EX | LOCK_NB can fail once.)
 *
 * Pure logic with no I/O or clock, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_SCREEN_H
#define FPVOS_SCREEN_H

enum { FPVOS_SCREEN_OURS, FPVOS_SCREEN_AWAY, FPVOS_SCREEN_LENT };

typedef struct {
    int has;                /* FPVOS_SCREEN_*: who really has it */
    int no_away, no_lend;   /* this asking is answered: no */
} fpvos_screen;

typedef struct {
    int away, lend;         /* somebody asks */
    int disarmed;           /* known to be */
    int busy;               /* our own menu is open over the picture, or the goggles record what the panel shows */
} fpvos_screen_in;

/* One look: who is to have it. Whoever that is has to be told fpvos_screen_done(), if it is not so already */
static inline int fpvos_screen_step(fpvos_screen *s, const fpvos_screen_in *in) {
    if (!in->away) s->no_away = 0;
    else if (s->has == FPVOS_SCREEN_LENT ? in->lend : in->busy && s->has == FPVOS_SCREEN_OURS) s->no_away = 1;
    if (!in->lend) s->no_lend = 0;
    else if (!in->disarmed || (s->has == FPVOS_SCREEN_AWAY ? in->away : in->busy && s->has == FPVOS_SCREEN_OURS)) s->no_lend = 1;
    if (s->has == FPVOS_SCREEN_AWAY) return in->away ? FPVOS_SCREEN_AWAY : FPVOS_SCREEN_OURS; /* never straight from one to the other */
    if (s->has == FPVOS_SCREEN_LENT) return in->lend && !s->no_lend ? FPVOS_SCREEN_LENT : FPVOS_SCREEN_OURS;
    return in->away && !s->no_away ? FPVOS_SCREEN_AWAY : in->lend && !s->no_lend ? FPVOS_SCREEN_LENT : FPVOS_SCREEN_OURS;
}
/* It was tried. Not ok: who asked does not get it; ours is tried again with the next look */
static inline void fpvos_screen_done(fpvos_screen *s, int to, int ok) {
    if (ok) s->has = to;
    else if (to == FPVOS_SCREEN_AWAY) s->no_away = 1;
    else if (to == FPVOS_SCREEN_LENT) s->no_lend = 1;
}
/* The answer, NULL: no file */
static inline const char *fpvos_screen_word(const fpvos_screen *s) {
    if (s->has == FPVOS_SCREEN_AWAY) return "away"; /* until it is back */
    if (s->has == FPVOS_SCREEN_LENT && !s->no_lend) return "lent";
    return s->no_away || s->no_lend ? "kept" : NULL;
}

#endif /* FPVOS_SCREEN_H */
