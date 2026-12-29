/*
 * radio_between.h — from one of our receivers straight to another one, without DJI's firmware in between. The same file is in each
 * receiver that can do it.
 *
 * Off unless the file run/radio/quick_change is there: then the home screen adds "next=<receiver>" to the request "none". The one that
 * lets go does not load DJI's firmware but resets the radio and leaves it in its ROM, where it cannot send. Its note gets a second line,
 * "between", and its lock is free. The home screen looks at the aircraft as always and names the next one, which takes its own note
 * first and drops this one then.
 *
 * Nothing comes of it (the home screen gives up, an aircraft came, the next one says why it cannot start, or 45 s): the one that let go
 * puts DJI's firmware back, as after a crash (between_step(), called by its part in DJI's user interface).
 *
 * Never two at the radio: who takes it writes its own note first and looks at the others' then, and so does who puts DJI's firmware
 * back. So at least one of two that begin in the same moment sees the other.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_BETWEEN_H
#define RADIO_BETWEEN_H

#include <sys/file.h>
#include "radio_obey.h"

#define RADIO_BETWEEN "between"
#ifndef RADIO_CHANGE_WAIT_MS
#define RADIO_CHANGE_WAIT_MS 25000      /* as long as DJI's firmware may need to come back */
#endif

typedef struct { const char *name, *note, *lock, *stock /* the lock of what puts its DJI firmware back; NULL: that holds `lock` */; } radio_peer;
/* Who can do it, both ways. The home screen has the same list (rust/disk/src/look.rs) */
static const radio_peer RADIO_PEERS[] = {
    { "analog",    RADIO_ROOT "/run/analog/radio",    RADIO_ROOT "/data/analog/service.lock", NULL },
    { "fpvos",     RADIO_ROOT "/run/fpvos/radio",     RADIO_ROOT "/run/fpvos/view.lock",     NULL },
    { "open_ofdm", RADIO_ROOT "/run/open_ofdm/radio", RADIO_ROOT "/run/open_ofdm/view.lock", RADIO_ROOT "/run/open_ofdm/stock.lock" },
};
enum { RADIO_PEER_N = sizeof RADIO_PEERS / sizeof *RADIO_PEERS };

static inline const radio_peer *radio_peer_of(const char *name) {
    for (int i = 0; i < RADIO_PEER_N; i++) if (!strcmp(RADIO_PEERS[i].name, name)) return &RADIO_PEERS[i];
    return NULL;
}

enum { RADIO_NOTE_NONE = 0, RADIO_NOTE_OURS /* a receiver's firmware is on the radio */, RADIO_NOTE_BETWEEN };
/* Not readable: as if a receiver had it */
static inline int radio_note_kind(const char *path) {
    char text[80], boot[64];
    if (radio_read(path, text, sizeof text) < 0) return errno == ENOENT ? RADIO_NOTE_NONE : RADIO_NOTE_OURS;
    const size_t n = strcspn(text, "\n");
    const int more = text[n] == '\n';
    text[n] = 0;
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (!boot[0]) return RADIO_NOTE_OURS;
    if (strcmp(text, boot) != 0) return RADIO_NOTE_NONE;        /* the goggles were restarted since */
    return more && !strcmp(text + n + 1, RADIO_BETWEEN "\n") ? RADIO_NOTE_BETWEEN : RADIO_NOTE_OURS;
}

/* The request says none, and that this one comes next: one of the list, not me. NULL: no such thing */
static inline const radio_peer *radio_next_peer(const char *me) {
    char text[512], boot[64], next[24];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (!radio_managed() || radio_read(RADIO_ROOT "/" RADIO_WANT_FILE, text, sizeof text) <= 0) return NULL;
    const radio_want w = radio_want_parse(text, boot);
    if (strcmp(w.source, RADIO_NONE) != 0 || !w.seq || !radio_field(text, "next", next, sizeof next)) return NULL;
    return strcmp(next, me) ? radio_peer_of(next) : NULL;
}

/* On the way out, once the radio rests in its ROM. 0, or -1: then DJI's firmware goes back as always */
static inline int radio_between_say(const char *me) {
    char boot[64], text[80];
    const radio_peer *p = radio_peer_of(me);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (!p || !boot[0]) return -1;
    snprintf(text, sizeof text, "%s\n" RADIO_BETWEEN "\n", boot);
    return radio_text_store(p->note, text);
}

/* The lock is taken, or cannot be looked at */
static inline int radio_lock_held(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno != ENOENT;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}
static inline int radio_peer_runs(const radio_peer *p) { return radio_lock_held(p->lock); }

/* For what puts DJI's firmware back, once it has its own lock: another one runs, so the radio is not mine to reset */
static inline int radio_peer_running(const char *me) {
    for (int i = 0; i < RADIO_PEER_N; i++) if (strcmp(RADIO_PEERS[i].name, me) != 0 && radio_peer_runs(&RADIO_PEERS[i])) return 1;
    return 0;
}

/* On the way in, after my own note was written and before the radio is touched: the others' "between" is over. 0; -1: another one still
 * has the radio or puts DJI's firmware back, also after RADIO_CHANGE_WAIT_MS. Then the caller drops its own note (unless it was "ours" before), does not try again, and leaves the radio and DJI's service alone on
 * its way out: they were never its own */
static inline int radio_between_over(const char *me, const volatile int *stop) {
    for (int i = 0; i < RADIO_PEER_N && radio_managed(); i++) {
        const radio_peer *p = &RADIO_PEERS[i];
        if (!strcmp(p->name, me)) continue;
        for (int ms = 0;; ms += 50) {
            const int kind = radio_note_kind(p->note);
            if (kind == RADIO_NOTE_BETWEEN) radio_note_drop(p->note);
            if (kind != RADIO_NOTE_OURS) break;
            if (ms >= RADIO_CHANGE_WAIT_MS || (stop && *stop)) return -1;
            usleep(50000);
        }
    }
    return 0;
}

/* Another one is at the radio, or waits for my note to go: it answers for the radio from here on. One that has only its lock does not:
 * it may end without ever touching the radio */
static inline int radio_peer_noted(const char *me) {
    for (int i = 0; i < RADIO_PEER_N; i++)
        if (strcmp(RADIO_PEERS[i].name, me) != 0 && radio_note_kind(RADIO_PEERS[i].note) != RADIO_NOTE_NONE) return 1;
    return 0;
}

/* Four times a second, by the part in DJI's user interface, while my own lock is free and nobody puts DJI's firmware back for me. RADIO_BETWEEN_NOT: my note says nothing of the
 * kind, go on as always. _KEEP: nothing to do. _BACK: put DJI's firmware back now; the note says "ours" again, so that the home screen
 * names nobody meanwhile */
#define RADIO_BETWEEN_TOLD (-1)         /* radio_gap.since: DJI's firmware was asked for */
enum { RADIO_BETWEEN_NOT = 0, RADIO_BETWEEN_KEEP, RADIO_BETWEEN_BACK };
static inline int radio_between_step(radio_gap *g, const char *me, int flying, int64_t now) {
    const radio_peer *mine = radio_peer_of(me);
    const int kind = mine ? radio_note_kind(mine->note) : RADIO_NOTE_NONE;
    if (kind == RADIO_NOTE_OURS && g->since == RADIO_BETWEEN_TOLD && (radio_peer_noted(me) || radio_peer_running(me))) {
        /* it began in the same moment. DJI's firmware is still being put back: my note stays, the other one waits for it */
        if (mine->stock && radio_lock_held(mine->stock)) return RADIO_BETWEEN_KEEP;
        if (!radio_peer_noted(me)) return RADIO_BETWEEN_KEEP;   /* only its lock: it takes the radio, or it goes and I put DJI's back */
        /* or that was refused: the other one has the radio, and waits for my note to go */
        radio_note_drop(mine->note);
        return RADIO_BETWEEN_KEEP;
    }
    if (kind != RADIO_NOTE_BETWEEN) return RADIO_BETWEEN_NOT;
    if (flying) return RADIO_BETWEEN_KEEP;                      /* as radio_give_back() */
    const radio_want w = radio_wanted_now();
    if (g->since <= 0 || g->seq != w.seq) *g = (radio_gap){ .seq = w.seq, .since = now };
    const int goes_on = radio_managed() && (radio_next_peer(me) || radio_peer_of(w.source)) && !radio_why_said(&w);
    if (goes_on && now - g->since < RADIO_KEEP_MS) return RADIO_BETWEEN_KEEP;
    if (radio_note_take(mine->note) != 0) return RADIO_BETWEEN_KEEP;            /* tried again in the next round */
    if (radio_peer_noted(me)) {
        radio_note_drop(mine->note);                            /* the next one is there after all, and answers for the radio */
        return RADIO_BETWEEN_KEEP;
    }
    if (radio_peer_running(me)) {                               /* only its lock: looked at again in the next round */
        (void)radio_between_say(me);
        return RADIO_BETWEEN_KEEP;
    }
    *g = (radio_gap){ .since = RADIO_BETWEEN_TOLD };
    return RADIO_BETWEEN_BACK;
}

#endif
