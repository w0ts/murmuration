/*
 * radio_pause.h: the picture of a receiver that runs makes room for a recording that Home plays; the radio stays with the receiver.
 * Off unless config/pause_for_recordings is there, and only with a home screen.
 *
 *   <receiver's own run folder>/list.lock   whoever needs the screen holds flock(LOCK_EX) on it. Let go, or dead: the picture comes back.
 *                                           (The receiver looks with LOCK_SH, so LOCK_EX | LOCK_NB can fail once: try again)
 *   run/radio/paused                        the receiver's answer, as long as the lock is held:
 *                                             boot=, source=<receiver>
 *                                             state=paused   the screen is free: the video plane and the GUI lease are given back
 *                                             state=no       the picture stays (why=...)
 *                                             state=back     it was paused and wants the screen again, now (why=...): whoever plays ends at
 *                                                            once. The receiver tries again until it has it, but it cannot take the screen
 *                                                            from a player that hangs: whoever started that one ends it 2 s after "back"
 *                                             armed=no       its own aircraft says that it is not armed;  armed=unknown  nothing says so
 *
 * "no" and "back" stay until the lock is let go: one asking, one pause. They come when an aircraft is armed, on DJI's link or, as far as
 * the receiver can tell, its own, and when the goggles record: that would record the recording.
 *
 * The same file in each receiver. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_PAUSE_H
#define RADIO_PAUSE_H

#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <unistd.h>

#include "radio_obey.h"

#define RADIO_PAUSE_SWITCH RADIO_ROOT "/config/pause_for_recordings"
#define RADIO_PAUSE_LOCK   "list.lock"
#define RADIO_PAUSED_FILE  RADIO_ROOT "/run/radio/paused"

enum { PAUSE_SHOW, PAUSE_AWAY };        /* what the receiver's picture should be */
typedef struct {
    int over;                           /* this asking is answered for good: no, or not any more */
    int away;                           /* the screen was given */
    char text[240];                     /* what the file says, "": nothing of ours */
} radio_pause;

static inline int radio_pause_on(void) { return radio_managed() && access(RADIO_PAUSE_SWITCH, F_OK) == 0; }

/* Somebody holds the lock at `path` */
static inline int radio_pause_asked(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

/* Why not, or NULL. own: the receiver's own aircraft, 1 armed, 0 not, -1 not known */
static inline const char *radio_pause_why(int own) {
    char text[256], on[4];
    if (own == 1 || access(RADIO_ROOT "/" RADIO_FLYING_FILE, F_OK) == 0) return "Not available: drone armed";
    if (radio_read(RADIO_ROOT "/run/radio/recording", text, sizeof text) > 0 && radio_field(text, "on", on, sizeof on) && on[0] == '1')
        return "The goggles are recording";
    return NULL;
}

static inline void radio_pause_say(radio_pause *p, const char *me, const char *state, int own, const char *why) {
    char text[sizeof p->text], boot[64];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    snprintf(text, sizeof text, "boot=%s\nsource=%s\nstate=%s\narmed=%s\n%s%s%s", boot, me, state, own == 1 ? "yes" : own == 0 ? "no" : "unknown",
             why ? "why=" : "", why ? why : "", why ? "\n" : "");
    if (strcmp(text, p->text) && radio_text_store(RADIO_PAUSED_FILE, text) == 0) memcpy(p->text, text, sizeof text);
}

/* Every round, some 10 to 20 a second. PAUSE_AWAY: give the screen if it is not given, then radio_pause_given(), each time: the asking may
 * be a new one. PAUSE_SHOW: keep it, or while p->away take it again, and once that worked radio_pause_shown() */
static inline int radio_pause_step(radio_pause *p, const char *me, int asked, int own, const char *why) {
    if (!asked) {
        if (p->text[0]) { (void)unlink(RADIO_PAUSED_FILE); p->text[0] = 0; }
        p->over = 0;
        return PAUSE_SHOW;
    }
    if (why && !p->over) {
        p->over = 1;
        radio_pause_say(p, me, p->away ? "back" : "no", own, why);
    }
    return p->over ? PAUSE_SHOW : PAUSE_AWAY;
}
/* ok: the plane and the lease are free. Else the answer is no */
static inline void radio_pause_given(radio_pause *p, const char *me, int own, int ok) {
    p->away = ok;
    p->over = !ok;
    radio_pause_say(p, me, ok ? "paused" : "no", own, ok ? NULL : "The screen cannot be given now");
}
static inline void radio_pause_shown(radio_pause *p) { p->away = 0; }

/* The receiver ends, or was killed (its worker in DJI's UI says so): nothing is said any more */
static inline void radio_pause_gone(const char *me) {
    char text[256], source[24];
    if (radio_read(RADIO_PAUSED_FILE, text, sizeof text) > 0 && radio_field(text, "source", source, sizeof source) && !strcmp(source, me))
        (void)unlink(RADIO_PAUSED_FILE);
}

#endif /* RADIO_PAUSE_H */
