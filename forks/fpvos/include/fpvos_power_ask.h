/*
 * fpvos_power_ask.h: how power and bandwidth are asked for: the lines on the session's socket. One request for each connection; "get", or a choice with
 * the value that was on the screen, so that one that comes late cannot raise anything.
 *
 * Pure logic with no I/O, for both sides.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_ASK_H
#define FPVOS_POWER_ASK_H

#include "fpvos_power_held.h"

#define FPVOS_ASK_FILE "link.sock" /* in fpvOS's run folder */
#define FPVOS_ASK_LINE 128u        /* with its end, and a 0 */

enum { FPVOS_ASK_GET, FPVOS_ASK_POWER, FPVOS_ASK_WIDTH };
typedef struct {
    int      what;
    uint32_t asker, number;
    uint8_t  air[4];      /* power */
    int      shown, wanted;
} fpvos_ask;

static inline int fpvos_ask_text(const fpvos_ask *a, char *out, size_t cap) {
    char unit[9];
    fpvos_unit_name(a->air, unit);
    const int n = a->what == FPVOS_ASK_GET ? snprintf(out, cap, "1 get\n")
                : a->what == FPVOS_ASK_POWER ? snprintf(out, cap, "1 power %08x %u %s %d %d\n", (unsigned)a->asker, (unsigned)a->number, unit, a->shown, a->wanted)
                                             : snprintf(out, cap, "1 width %08x %u %d %d\n", (unsigned)a->asker, (unsigned)a->number, a->shown, a->wanted);
    return n > 0 && (size_t)n < cap ? n : -1;
}

/* 1: such a line, byte for byte as fpvos_ask_text() writes it, with values there are */
static inline int fpvos_ask_read(const char *line, size_t n, fpvos_ask *a) {
    char same[FPVOS_ASK_LINE], unit[9] = "00000000";
    unsigned asker = 0, number = 0, b[4];
    memset(a, 0, sizeof *a);
    if (n >= sizeof same || strlen(line) != n) return 0;
    if (sscanf(line, "1 power %8x %10u %8s %6d %6d", &asker, &number, unit, &a->shown, &a->wanted) == 5) a->what = FPVOS_ASK_POWER;
    else if (sscanf(line, "1 width %8x %10u %6d %6d", &asker, &number, &a->shown, &a->wanted) == 4) a->what = FPVOS_ASK_WIDTH;
    if (sscanf(unit, "%2x%2x%2x%2x", &b[0], &b[1], &b[2], &b[3]) != 4) return 0;
    for (int i = 0; i < 4; i++) a->air[i] = (uint8_t)b[i];
    a->asker = asker, a->number = number;
    if (a->what == FPVOS_ASK_POWER && (!number || !fpvos_held_is_mw(a->shown) || !fpvos_held_is_mw(a->wanted))) return 0;
    if (a->what == FPVOS_ASK_WIDTH && (!number || !fpvos_held_is_mhz(a->shown) || !fpvos_held_is_mhz(a->wanted))) return 0;
    return fpvos_ask_text(a, same, sizeof same) == (int)n && !memcmp(same, line, n);
}

/* The answer to "get", after its "1 ": the unit that is linked, or was last, and what is held for it; the bandwidth is everybody's */
enum { FPVOS_UNIT_NONE, FPVOS_UNIT_LINKED, FPVOS_UNIT_LOST };
typedef struct {
    int     unit;
    uint8_t air[4];
    int     mw, mw_kept, mhz, mhz_kept; /* kept: 0 never, 1 saving, 2 saved, 3 not saved, as in fpvos_held_word */
} fpvos_state;

static const char *const k_fpvos_state_unit[] = { "none", "linked", "lost" };
static const char *const k_fpvos_state_kept[] = { "never", "saving", "saved", "notsaved" };

static inline int fpvos_state_text(const fpvos_state *s, char *out, size_t cap) {
    char unit[9] = "-";
    if (s->unit != FPVOS_UNIT_NONE) fpvos_unit_name(s->air, unit);
    const int n = snprintf(out, cap, "state %s %s %d %s %d %s", k_fpvos_state_unit[s->unit], unit, s->unit ? s->mw : 0, s->unit ? k_fpvos_state_kept[s->mw_kept] : "-", s->mhz,
                           k_fpvos_state_kept[s->mhz_kept]);
    return n > 0 && (size_t)n < cap ? n : -1;
}

static inline int fpvos_word_at(const char *const *k, int n, const char *word) {
    for (int i = 0; i < n; i++)
        if (!strcmp(k[i], word)) return i;
    return -1;
}

/* 1: such an answer, byte for byte as fpvos_state_text() writes it, with values there are */
static inline int fpvos_state_read(const char *line, fpvos_state *s) {
    char same[FPVOS_ASK_LINE], unit[8], air[9], mw_kept[10], mhz_kept[10];
    unsigned b[4] = { 0 };
    memset(s, 0, sizeof *s);
    if (sscanf(line, "state %7s %8s %6d %9s %6d %9s", unit, air, &s->mw, mw_kept, &s->mhz, mhz_kept) != 6) return 0;
    s->unit = fpvos_word_at(k_fpvos_state_unit, 3, unit);
    s->mw_kept = s->unit ? fpvos_word_at(k_fpvos_state_kept, 4, mw_kept) : 0;
    s->mhz_kept = fpvos_word_at(k_fpvos_state_kept, 4, mhz_kept);
    if (s->unit < 0 || s->mw_kept < 0 || s->mhz_kept < 0 || !fpvos_held_is_mhz(s->mhz) || (s->unit && !fpvos_held_is_mw(s->mw))) return 0;
    if (s->unit && sscanf(air, "%2x%2x%2x%2x", &b[0], &b[1], &b[2], &b[3]) != 4) return 0;
    for (int i = 0; i < 4; i++) s->air[i] = (uint8_t)b[i];
    return fpvos_state_text(s, same, sizeof same) > 0 && !strcmp(same, line);
}

#endif /* FPVOS_POWER_ASK_H */
