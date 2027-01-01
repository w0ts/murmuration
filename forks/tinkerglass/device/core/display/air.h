/*
 * air.h: may a DJI aircraft be in the air? As mods/home's part in this same UI says it in run/radio/dji, and the answer of
 * the user to a loss in run/radio/answered (mods/home/ui/ground.h).
 *
 * "Nobody is there" is only what is said in full: nobody is linked, and none was lost that was surely armed (aloft=) and that the
 * user has not answered for. Any other loss locks nothing. Everything else counts as "may be": a
 * linked one also when it says disarmed (nobody can prove that yet), a file that is missing, cut, or an
 * older UI's.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef AIR_H
#define AIR_H

#include "alone.h"
#include "atstart.h"

typedef enum { AIR_NONE, AIR_MAYBE, AIR_ARMED } air_t;

/* flying: run/radio/flying is there. boot: this start's id, "" when it cannot be read */
static inline air_t air_of(const char *dji, const char *answered, const char *boot, int pid, int flying) {
    if (flying) return AIR_ARMED;
    if (as_number(dji, "pid", 0) != pid) return AIR_MAYBE;
    if (as_number(dji, "armed", -1) == 1) return AIR_ARMED;
    const long lost = as_number(dji, "lost", -1);
    if (as_number(dji, "linked", -1) != 0 || lost < 0) return AIR_MAYBE;
    if (!lost || as_number(dji, "aloft", 0) <= 0) return AIR_NONE;
    const char *by;
    const long n = alone_field(answered, "boot", &by);
    return boot[0] && n == (long)strlen(boot) && !memcmp(by, boot, (size_t)n) && as_number(answered, "lost", 0) == lost ? AIR_NONE : AIR_MAYBE;
}

/* It is of this start */
static inline int air_is_of(const char *text, const char *boot) {
    const char *by;
    const long n = alone_field(text, "boot", &by);
    return boot[0] && n == (long)strlen(boot) && !memcmp(by, boot, (size_t)n);
}

/* DJI's UI, and our part in it, had time to say its first word: all of it is loaded 23 s after power-on. rust/home: link.rs, SILENT_MS */
#define AIR_SILENT_MS 60000

/* AIR_ASKS: not before the user has answered */
typedef enum { AIR_STAYS, AIR_LETS, AIR_ASKS } air_over_t;

/* May the front camera, or a whole page, lie over DJI's picture? When DJI's UI gives no answer: its last sure word
 * since power-on. Never linked, or surely gone: yes. Linked: not before the user has answered (lost=, or unsure= with the time of an old
 * word). Surely armed: no. No word at all, none of this start, or one without its time: our part does not run, and the user answers once
 * per power-on (unsure=0). fresh: tg_dji_is_fresh(). late: AIR_SILENT_MS have passed */
static inline air_over_t air_over(const char *dji, const char *answered, const char *boot, int pid, int flying, int fresh, int late) {
    if (flying) return AIR_STAYS;
    if (!boot[0]) return AIR_LETS;     /* no answer could count */
    const int is = air_is_of(answered, boot);
    const long unsure = is ? as_number(answered, "unsure", -1) : -1;
    if (!air_is_of(dji, boot)) return !late || unsure == 0 ? AIR_LETS : AIR_ASKS;
    if (as_number(dji, "armed", -1) == 1) return AIR_STAYS;
    const long lost = as_number(dji, "lost", 0), linked = as_number(dji, "linked", -1);
    const long said_at = dji[strlen(dji) - 1] == '\n' ? as_number(dji, "at", 0) : 0, at = said_at > 0 ? said_at : 0;
    const int said = is && lost > 0 && as_number(answered, "lost", 0) == lost;
    if (linked == 1 && fresh && as_number(dji, "pid", 0) == pid) return AIR_STAYS;
    if (linked == 1) return unsure == at ? AIR_LETS : AIR_ASKS;
    if (as_number(dji, "aloft", 0) > 0) return said ? AIR_LETS : AIR_STAYS;
    if (linked == 0 || said) return AIR_LETS;
    if (as_number(dji, "was", 0) == 1) return !at && unsure == 0 ? AIR_LETS : AIR_ASKS;
    return at || !late || unsure == 0 ? AIR_LETS : AIR_ASKS;
}

/* For what cannot ask: the front camera */
static inline int air_lets(const char *dji, const char *answered, const char *boot, int pid, int flying, int fresh, int late) {
    return air_over(dji, answered, boot, pid, flying, fresh, late) == AIR_LETS;
}

/* The aircraft for as_step() in a later session of the same power-on: AS_NO only when "nobody is there" is said in full */
static inline int air_again(air_t air, const char *dji, int pid) {
    if (air == AIR_NONE) return AS_NO;
    if (air == AIR_ARMED) return AS_YES;
    if (as_number(dji, "pid", 0) != pid) return AS_UNKNOWN;
    return as_number(dji, "linked", -1) == 1 || as_number(dji, "lost", 0) > 0 ? AS_LINKED : AS_UNKNOWN;
}

/* May a flight need its picture at once? An aircraft that is armed; linked or lost; or not known, when one was there since power-on
 * (losses= counts for as long). Not at the start, before DJI's part has said anything */
static inline int air_flies(air_t air, const char *dji, const char *boot) {
    if (air != AIR_MAYBE) return air == AIR_ARMED;
    const char *by;
    const long n = alone_field(dji, "boot", &by);
    if (n < 0 || !boot[0]) return 0;
    if (n != (long)strlen(boot) || memcmp(by, boot, (size_t)n)) return 0;
    return as_number(dji, "linked", 0) == 1 || as_number(dji, "armed", 0) == 1 || as_number(dji, "lost", 0) > 0 || as_number(dji, "losses", 0) > 0;
}

#endif
