/*
 * air.h: may a DJI aircraft be in the air? As mods/home's part in this same UI says it in run/radio/dji, and the answer of
 * the user to a loss in run/radio/answered (mods/home/ui/ground.h).
 *
 * "Nobody is there" is only what is said in full: nobody is linked, and no loss is open. Everything else counts as "may be": a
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
    if (!lost) return AIR_NONE;
    const char *by;
    const long n = alone_field(answered, "boot", &by);
    return boot[0] && n == (long)strlen(boot) && !memcmp(by, boot, (size_t)n) && as_number(answered, "lost", 0) == lost ? AIR_NONE : AIR_MAYBE;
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
