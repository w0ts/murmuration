/*
 * fpvos_power_say.h: one choice of power or bandwidth, said to the session over its socket (fpvos_power_ask.h), or "get".
 * It never waits: fpvos_say_step() is called again and again.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_SAY_H
#define FPVOS_POWER_SAY_H

#include "fpvos_power_ask.h"

#define FPVOS_SAY_FIRST_MS 1000  /* no "taken" by then: it counts as not taken */
#define FPVOS_SAY_SAVED_MS 10000 /* and stored by then */

enum { FPVOS_SAY_IDLE, FPVOS_SAY_ASKED, FPVOS_SAY_TAKEN, FPVOS_SAY_SAVED, FPVOS_SAY_NOT_SAVED, FPVOS_SAY_NOT_TAKEN, FPVOS_SAY_NO_UNIT, FPVOS_SAY_NOBODY, FPVOS_SAY_OTHER };

typedef struct {
    int       fd; /* 1 + it, 0: none */
    int       is;
    int64_t   since;
    fpvos_ask ask;
    char      line[64];
    size_t    n;
    fpvos_state state; /* FPVOS_ASK_GET, once it is FPVOS_SAY_SAVED */
} fpvos_say;

/* `what`, the address, and the two values are the caller's; one before it is given up */
void fpvos_say_begin(fpvos_say *s, const fpvos_ask *ask, int64_t now_ms);
/* FPVOS_SAY_* as of now */
int  fpvos_say_step(fpvos_say *s, int64_t now_ms);
void fpvos_say_end(fpvos_say *s);

static inline int fpvos_say_runs(const fpvos_say *s) { return s->is == FPVOS_SAY_ASKED || s->is == FPVOS_SAY_TAKEN; }

/* For the row, NULL: nothing to say */
static inline const char *fpvos_say_text(int is) {
    static const char *const k[] = { NULL, "Saving", "Saving", NULL, "Not saved", "Not accepted by fpvOS", "No VTX linked", "fpvOS off", "Changed meanwhile" };
    return is >= 0 && is < (int)(sizeof k / sizeof k[0]) ? k[is] : NULL;
}

#endif /* FPVOS_POWER_SAY_H */
