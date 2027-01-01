/*
 * dji_say.h: what is known about the aircraft on DJI's own link, and the text of run/radio/dji.
 *
 * The goggles carry the DJI remote's control: taking the radio away while an aircraft is armed is a failsafe. So a linked one is
 * armed=1 or armed=-1, never armed=0. DJI's "motors on" is 0 until a flight controller has reported, and it stays an old 0
 * when DJI's radio does not answer any more, or the flight controller's wire is out. armed=0 only means that
 * nobody is linked, and none was lost. A loss is a loss, whatever was said before, and the user is asked.
 *
 * An air unit that does not come back within DJI_GONE_MS is no longer in the air: then nothing is asked. This
 * is the only place that knows the time. Everybody else reads lost=: it is 0 again. The time runs only while DJI's radio
 * answers that nobody is linked. After any silence it begins again, and nobody guesses: it never ends early. One of DJI's own
 * drones flies home by itself, for minutes: it is asked about until the user answers, and so is one of a type nobody knows.
 *
 * aloft=<n> is the open loss of one whose motors were on when its link went; 0: of none that is known. It ends when one is linked
 * again, when the loss ends, and with the user's answer. What covers DJI's picture or shares the goggles' waits for that alone
 * (only a sure "armed" locks, and "not known" never does). was=1, only beside linked=-1: one was linked at the
 * last sure word, and it is asked about; without it there was none, or it was surely gone. Who takes the radio goes by lost=, and asks.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_DJI_SAY_H
#define HOME_DJI_SAY_H

#include <stdint.h>
#include <stdio.h>

#define DJI_SAY_MOST 256
#define DJI_CALM_MS  10000
#ifndef DJI_GONE_MS
#define DJI_GONE_MS  30000
#endif
#define DJI_STEP_MS  1000       /* two looks further apart than this: nobody listened in between */

typedef struct {
    int linked, armed;          /* 1, 0; -1: not known */
    int lost;                   /* the number of the last loss; 0: nothing to fear */
    int losses;
    int aloft;                  /* the open loss of one that was surely armed; 0: none */
    int was;                    /* one was linked at the last sure word about the link */
    int type, mixed, unit;      /* DJI's type of the linked or lost one; it changed in this link; surely an air unit */
    int owes;                   /* the last loss of one that is not surely an air unit, until the user has answered for it */
    int heard;                  /* DJI's radio has said itself, twice, that nobody is linked */
    int64_t waited, waited_at;
    int64_t until;              /* armed for so long, whatever comes */
} dji_track;

/* Every look. linked: -1 when DJI's UI cannot be asked */
static inline dji_track dji_track_step(dji_track t, int linked, int motors, int64_t now) {
    if (linked == 1) {
        if (t.linked != 1) t.type = t.mixed = t.unit = 0;
        t.until = motors ? now + DJI_CALM_MS : 0;
        t.armed = motors ? 1 : -1;
        t.lost = t.aloft = 0;
    } else {
        if (t.linked == 1) { t.lost = ++t.losses; t.aloft = t.armed == 1 ? t.lost : 0; }
        t.armed = now < t.until ? 1 : t.lost || linked < 0 ? -1 : 0;
    }
    t.linked = linked;
    if (linked >= 0) t.was = linked == 1;
    return t;
}

/* DJI's product types on fw 01.00.1600 (mods/aircraft_list): O3, O4 and O4 Pro */
static inline int dji_is_air_unit(int type) { return type == 124 || type == 140 || type == 141; }

/* After each step. type: the one chosen in DJI's list, DJI links no other; 0: not known. hears: DJI's radio just answered that
 * nobody is linked. answered: the loss that the user has answered for. now: a clock that goes on while the goggles sleep */
static inline dji_track dji_track_wait(dji_track t, int type, int hears, int answered, int64_t now) {
    const int64_t step = now - t.waited_at;
    t.waited_at = now;
    if (t.linked == 1) {
        if (!t.type) t.type = type;
        else if (type != t.type) t.mixed = 1;       /* chosen anew: which one this link is about is not sure any more */
        t.unit = dji_is_air_unit(t.type) && !t.mixed;
    }
    if (t.linked != 1 && t.lost && !t.unit && t.lost != answered) t.owes = t.lost;
    if (t.owes && answered >= t.owes) t.owes = 0;   /* he was asked about all of them */
    if (t.linked != 0 || !t.lost || t.owes || !hears || step < 0 || step > DJI_STEP_MS) t.waited = 0;
    else if ((t.waited += step) >= DJI_GONE_MS) t.lost = 0;
    if (!t.lost || answered >= t.aloft) t.aloft = 0;
    return t;
}

/* DJI's UI was started again by itself. linked, lost, losses, unit, owes: what it wrote last. An aircraft that was there may be flying. No
 * number is given twice until the goggles are switched off: the user may have answered for it */
static inline dji_track dji_track_again(int linked, int lost, int losses, int unit, int owes) {
    dji_track t = { .linked = -1, .armed = -1, .lost = lost, .losses = losses > lost ? losses : lost, .unit = unit == 1, .owes = owes };
    if (linked != 0) t.lost = ++t.losses;
    if (t.lost && !t.unit) t.owes = t.lost;     /* here, too: the first look may already say connected */
    return t;
}

/* ... and what it wrote last of the motors: armed, aloft */
static inline dji_track dji_track_aloft(dji_track t, int armed, int aloft) {
    t.aloft = armed == 1 || aloft > 0 ? t.lost : 0;
    return t;
}

/* ... and whether one was linked at its last sure word: linked, was */
static inline dji_track dji_track_was(dji_track t, int linked, int was) {
    t.was = linked == 1 || (linked < 0 && was == 1);
    return t;
}

/* DJI's product types on fw 01.00.1600 (mods/aircraft_list). "": another one */
static inline const char *dji_model(int type) {
    static const struct { int type; const char *name; } T[] = {
        { 152, "Avata 2" }, { 159, "Avata 360" }, { 182, "Neo" }, { 158, "Neo 2" }, { 289, "Avata" }, { 124, "O3 Air Unit" },
        { 140, "O4 Air Unit" }, { 141, "O4 Air Unit Pro" }, { 120, "Air 3" }, { 126, "Mini 4 Pro" },
    };
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) if (T[i].type == type) return T[i].name;
    return "";
}

/* quality: DJI's own percent; -1: it said nothing yet */
static inline int dji_bars(int quality) { return quality <= 0 ? 0 : quality > 75 ? 4 : (quality + 24) / 25; }

/* id: dji_id.h; "": not known (yet) */
static inline void dji_say(char *out, size_t cap, const char *boot, int pid, const dji_track *t, int type, int quality, const char *id) {
    char signal[16] = "", who[32] = "";
    if (t->linked == 1 && quality >= 0) snprintf(signal, sizeof signal, "signal=%d\n", dji_bars(quality));
    if (t->linked == 1 && id[0]) snprintf(who, sizeof who, "id=%s\n", id);
    const char *heard = t->linked == 0 && t->heard ? "heard=1\n" : "";
    const char *was = t->linked < 0 && t->was ? "was=1\n" : "";
    snprintf(out, cap, "boot=%s\npid=%d\nlinked=%d\narmed=%d\nlost=%d\naloft=%d\nlosses=%d\nunit=%d\nowes=%d\ntype=%d\naircraft=%s\n%s%s%s%s", boot, pid, t->linked, t->armed, t->lost, t->aloft, t->losses, t->unit, t->owes, type, dji_model(type), signal, who, heard, was);
}

#endif
