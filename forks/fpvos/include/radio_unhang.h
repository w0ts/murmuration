/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * radio_unhang.h: a receiver that hangs is ended, so that DJI gets the radio and the screen back. For the receiver's part in DJI's
 * UI, after radio_obey.h. The same file in Analog, HDZero and fpvOS.
 *
 * Only once the home screen wants the radio back: the user has asked for the stop then. In flight nobody is ended unasked, for with
 * Analog the picture can go on while only its service hangs. And never while a DJI aircraft is known as armed. While that is not
 * known it is ended all the same: with our firmware on the radio DJI's remote has no link, and only this brings it back.
 *
 * The sign is radio_hung.h's: the main thread has not run at all. It is counted before the stop too. First SIGTERM: it interrupts
 * a wait without an end, and the receiver gives the radio back itself. SIGKILL when it does not even wake up for that, or
 * stands still once more. What is left behind then the receiver's usual way back mends, as after any crash.
 *
 * One that still writes a recording to the card is left alone while that goes on: a thread of its own says how far it is
 * (radio_writes_say). The card may stand still for RADIO_WRITES_MS, and after
 * RADIO_WRITES_MOST_MS the count begins all the same: a recording that never ends keeps nobody for longer than 60 s after the stop.
 */
#ifndef RADIO_UNHANG_H
#define RADIO_UNHANG_H

#include "radio_hung.h"

#ifndef RADIO_OBEY_H
#error "radio_obey.h comes first"
#endif

#define RADIO_HANGS_MS 20000    /* also while the radio is loaded: a single wait for its USB takes up to 15 s (load.c, s2_loader.c) */
#ifndef RADIO_HANGS_SOON_MS             /* tests have their own */
#define RADIO_HANGS_SOON_MS 5000        /* where the receiver says that it does not load */
#endif
#define RADIO_WAKES_MS 2000
#define RADIO_WRITES_MS 30000
#define RADIO_WRITES_MOST_MS 40000      /* as long as closing takes at most (rec_close.h); RADIO_HANGS_MS come after it */
#define RADIO_WRITES_FILE "writes"      /* in the receiver's run directory, in RAM: "<pid> <bytes written>" */

typedef struct {
    radio_hung h;
    unsigned long long start, asleep;   /* which one it is; how often it had run when it was asked to end */
    int told;                           /* 0, or RADIO_UNHANG_* of the last step */
    char wrote[48];                     /* what it last said of its recording, and for how many rounds */
    int same;
    int asked;                          /* rounds since it was to end */
} radio_unhang;

enum { RADIO_UNHANG_NOT = 0, RADIO_UNHANG_ASKED, RADIO_UNHANG_KILLED, RADIO_UNHANG_STAYS /* in a driver: only off and on helps */ };

/* The program that holds the lock at `path`, when its command line has `name` in it; or 0 */
static inline long radio_unhang_holder(const char *path, const char *name) {
    char cmd[300], proc[48];
    const int pid = radio_lock_holder(path);
    snprintf(proc, sizeof proc, "/proc/%d/cmdline", pid);
    return pid > 1 && radio_read(proc, cmd, sizeof cmd) > 0 && strstr(cmd, name) ? pid : 0;
}

/* In the receiver, a few times a second, with busy while a recording is written or closed. Not from its main thread: that is the
 * one watched */
static inline int radio_writes_say(const char *path, int busy, unsigned long long bytes) {
    static int said;
    char text[48];
    if (!busy) {
        if (said) (void)unlink(path);
        return said = 0;
    }
    said = 1;
    snprintf(text, sizeof text, "%ld %llu\n", (long)getpid(), bytes);
    return radio_text_store(path, text);
}

/* Every round: is it at a recording that goes on? */
static inline int radio_unhang_writes(radio_unhang *u, long pid, const char *path, int round_ms) {
    char text[48];
    long of = 0;
    if (!path || radio_read(path, text, sizeof text) <= 0 || sscanf(text, "%ld", &of) != 1 || of != pid) {
        u->wrote[0] = 0;
        return 0;
    }
    if (strcmp(text, u->wrote)) {
        snprintf(u->wrote, sizeof u->wrote, "%s", text);
        u->same = 0;
    } else u->same++;
    return u->same * round_ms < RADIO_WRITES_MS;
}

/* Every round, with 0 while it does not run. may: it is to end, and may be ended. round_ms: from one round to the next.
 * writes: where it says how its recording goes, or NULL. Each RADIO_UNHANG_* comes once */
static inline int radio_unhang_step(radio_unhang *u, long pid, int may, int limit_ms, int round_ms, const char *writes) {
    const unsigned long long start = pid > 1 ? leftover_start(pid) : 0;
    if (!start || start != u->start || pid != u->h.pid) *u = (radio_unhang){ .start = start };
    if (!start) return RADIO_UNHANG_NOT;
    const int still = radio_hung_rounds(&u->h, pid) * round_ms, records = radio_unhang_writes(u, pid, writes, round_ms);
    u->asked = may ? u->asked + 1 : 0;
    if (may && records && u->asked * round_ms < RADIO_WRITES_MOST_MS) {
        u->h.rounds = 0;                /* it has the whole time once the file is closed */
        return RADIO_UNHANG_NOT;
    }
    if (!may || u->told == RADIO_UNHANG_STAYS) return RADIO_UNHANG_NOT;
    const int wakes = u->told && u->h.runs == u->asleep;       /* it has not run since */
    if (still < (wakes ? RADIO_WAKES_MS : limit_ms)) return RADIO_UNHANG_NOT;
    if (u->told < RADIO_UNHANG_KILLED && leftover_start(pid) == start)
        (void)kill((pid_t)pid, u->told ? SIGKILL : SIGTERM);
    u->asleep = u->h.runs;
    u->h.rounds = 0;
    return ++u->told;
}

/* For the home screen, which shows it when the radio is back. Not when it has asked for another receiver meanwhile */
static inline int radio_unhang_say(const char *me, const char *why) {
    char text[160];
    const radio_want w = radio_wanted_now();
    if (!radio_managed() || strcmp(w.source, RADIO_NONE) != 0) return 0;
    snprintf(text, sizeof text, "seq=%u\nsource=%s\nwhy=%.*s\n", w.seq, me, RADIO_WHY_MAX - 1, why);
    return radio_text_store(RADIO_ROOT "/" RADIO_WHY_FILE, text);
}

#endif
