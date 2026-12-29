/*
 * sound_who.h: which of DJI's notes can be a battery warning. Those are always heard (sound.c).
 *
 * DJI's player makes its notes on a thread of its own, some time after a sound was asked for, and a note does not say what
 * it belongs to. So this keeps what was asked for: a note is another sound's only while one of those can be sounding and no
 * battery warning can. In doubt it is the battery's.
 *
 * What the names are for was read in DJI's UI, firmware 01.00.1600 (libew_gls.so), where each sound is asked for:
 *   18-WarnLowPower.wav         the goggles' battery is low: DuOSD::GlassBatteryIndicator, again every 10 s until it is not
 *   19-WarnBatteryOverheat.wav  it is too hot: the same place, every 5 s
 * No other sound there is about a battery. The library that plays them (libapp_util.so) knows 9 names and has neither: it
 * writes "audio file not mapped" and plays the pattern B_INVALID, which makes a sound only if buzzer.json has one of that
 * name. So who_due() tells when DJI has asked for a warning and no note came; Home makes the beep then.
 *
 * No state of its own, no clock: a test drives it (test/who_test.c). SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_SOUND_WHO_H
#define HOME_SOUND_WHO_H

#include <stddef.h>
#include <stdint.h>
#include <string.h>

enum { WHO_ROUNDS = 8 };        /* sounds that repeat at the same time */
#define WHO_OTHER_MS   3000     /* a sound that is not the battery's is over by then; later notes are somebody else's */
#define WHO_BATTERY_MS 10000    /* and one that can be the battery's by then, also behind others that wait */
#define WHO_WAIT_MS    1500     /* DJI's own note has come by then, or does not come */
#define WHO_LEAST_MS   3000     /* never more often than this, whatever was asked for */

enum { WHO_NONE, WHO_LOW, WHO_HOT, WHO_MAYBE };     /* battery: surely not, low, too hot, not known */

typedef struct {
    unsigned id;
    int used, battery;
    int64_t due, every;             /* no note until then: Home makes one; ms */
} who_round;

typedef struct {
    who_round r[WHO_ROUNDS];
    int64_t other_until, battery_until;
    int full;                       /* one did not fit: nothing is sure any more */
} who;

/* Sounds that DJI's UI asks for at a place that has nothing to do with a battery */
static inline int who_battery(const char *wav) {
    static const char *const OTHER[] = {
        "15-MoveFocus.wav", "3-Selector.wav", "5-SwitchSelectedBox.wav", "2-ButtonAndSelectBox.wav", "6-EnterMenu.wav",
        "17-SubMenu.wav", "4-Back.wav", "7-ExitMenu.wav", "16-ParentMenu.wav", "13-Connecting.wav", "13-Connected.wav",
        "8-SingleShooting.wav", "11-StartRecording.wav", "12-StopRecording.wav", "TurnOn.wav", "TurnOff.wav",
        "10-ObstacleAvoid.wav", "22-WarnADS-B.wav", "23-WarnDeepSleep.wav", "virtual_buzzer_DIDIDI.wav",
    };
    const char *base = wav ? strrchr(wav, '/') : NULL;
    base = base ? base + 1 : wav;
    if (!base) return WHO_MAYBE;
    if (!strcmp(base, "18-WarnLowPower.wav")) return WHO_LOW;
    if (!strcmp(base, "19-WarnBatteryOverheat.wav")) return WHO_HOT;
    for (size_t i = 0; i < sizeof OTHER / sizeof OTHER[0]; i++) if (!strcmp(OTHER[i], base)) return WHO_NONE;
    return WHO_MAYBE;
}

static inline void who_tail(who *w, int battery, int64_t now) {
    int64_t *until = battery == WHO_NONE ? &w->other_until : &w->battery_until;
    const int64_t t = now + (battery == WHO_NONE ? WHO_OTHER_MS : WHO_BATTERY_MS);
    if (t > *until) *until = t;
}

static inline who_round *who_find(who *w, unsigned id, int used) {
    for (int i = 0; i < WHO_ROUNDS; i++) if (w->r[i].used == used && (!used || w->r[i].id == id)) return &w->r[i];
    return NULL;
}

static inline int who_weight(int battery) { return battery == WHO_NONE ? 0 : battery == WHO_MAYBE ? 1 : 2; }

static inline who_round *who_weakest(who *w) {
    who_round *r = &w->r[0];
    for (int i = 1; i < WHO_ROUNDS; i++) if (who_weight(w->r[i].battery) < who_weight(r->battery)) r = &w->r[i];
    return r;
}

/* DJI's UI asks for a sound: once, or again every `every` ms until it is stopped */
static inline void who_ask(who *w, unsigned id, const char *wav, int repeats, unsigned every, int64_t now) {
    const int battery = who_battery(wav);
    who_tail(w, battery, now);
    if (!repeats) return;
    who_round *r = who_find(w, id, 1);
    if (!r) r = who_find(w, id, 0);
    if (!r) {                       /* no room: nothing is sure any more, and a battery warning takes the place of one that is none */
        w->full = 1;
        r = who_weakest(w);
        if (who_weight(battery) <= who_weight(r->battery)) return;
    }
    *r = (who_round){ .id = id, .used = 1, .battery = battery, .due = now + WHO_WAIT_MS, .every = every < WHO_LEAST_MS ? WHO_LEAST_MS : every };
}

static inline void who_stop(who *w, unsigned id, int64_t now) {
    who_round *r = who_find(w, id, 1);
    if (!r) return;
    who_tail(w, r->battery, now);
    r->used = 0;
}

/* A note at this moment is surely not a battery warning */
static inline int who_other(const who *w, int64_t now) {
    int other = now < w->other_until;
    if (w->full || now < w->battery_until) return 0;
    for (int i = 0; i < WHO_ROUNDS; i++) {
        if (!w->r[i].used) continue;
        if (w->r[i].battery != WHO_NONE) return 0;
        other = 1;
    }
    return other;
}

static inline int who_warns(const who_round *r) { return r->used && (r->battery == WHO_LOW || r->battery == WHO_HOT); }

/* DJI's player made a note. It counts as the warning's unless another sound was just asked for. DJI counts its pause in steps
 * of 1 ms that take longer than that, so its next one may be late by a quarter */
static inline void who_note(who *w, int64_t now) {
    if (now < w->other_until) return;
    for (int i = 0; i < WHO_ROUNDS; i++) if (who_warns(&w->r[i])) w->r[i].due = now + w->r[i].every * 5 / 4 + WHO_WAIT_MS;
}

/* A battery warning is asked for: who_due() has to be asked now and then */
static inline int who_waits(const who *w) {
    for (int i = 0; i < WHO_ROUNDS; i++) if (who_warns(&w->r[i])) return 1;
    return 0;
}

/* The warning that DJI asked for and that nobody heard: Home makes it now, and again after the pause DJI asked for */
static inline int who_due(who *w, int64_t now) {
    for (int i = 0; i < WHO_ROUNDS; i++) {
        if (!who_warns(&w->r[i]) || now < w->r[i].due) continue;
        w->r[i].due = now + w->r[i].every;
        return w->r[i].battery;
    }
    return WHO_NONE;
}

#endif
