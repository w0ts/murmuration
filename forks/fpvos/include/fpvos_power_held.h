/*
 * fpvos_power_held.h: the air unit's power and the bandwidth as the session holds them. It alone reads and writes their files, and hands the receiver
 * one word: the values, and for which air unit the power is. No receiver, list or menu decides what counts (the files: fpvos_power_files.h; who asks:
 * fpvos_power_keep.h).
 *
 * Pure logic with no I/O: the word, the text of a file, and what the files of older versions say.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_HELD_H
#define FPVOS_POWER_HELD_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_air.h"
#include "fpvos_unit.h"

/* Decision A: the power of an air unit nobody has chosen one for. What is damaged, lost or cannot be read is always the least */
#ifndef FPVOS_HELD_NOBODY_MW
#define FPVOS_HELD_NOBODY_MW 25
#endif
#define FPVOS_HELD_LEAST_MW  25
#define FPVOS_HELD_LEAST_MHZ 10
#define FPVOS_HELD_USUAL_MHZ 20

/* The settings of an air unit's camera, and the mark whose they are: a name of their own, for an older version goes on with "unit" */
#define FPVOS_PICTURE_FILE "picture"

static inline int fpvos_held_is_mw(int mw) { return fpvos_air_level(mw) >= 0; }
static inline int fpvos_held_is_mhz(int mhz) { return mhz == 5 || mhz == 10 || mhz == 20 || mhz == 40; }

/* ---- the word: written and read in one step, so never half of one and half of another ---- */

enum { FPVOS_KEPT_NEVER, FPVOS_KEPT_SAVING, FPVOS_KEPT_SAVED, FPVOS_KEPT_NOT }; /* never: nobody chose it */

typedef struct {
    int     valid;  /* there is a power, and it is `air`'s */
    uint8_t air[4];
    int     mw, mhz;
    int     kept;   /* of the power */
} fpvos_held_word;

static inline uint32_t fpvos_held_air(const uint8_t air[4]) { return (uint32_t)air[0] << 24 | (uint32_t)air[1] << 16 | (uint32_t)air[2] << 8 | air[3]; }

static inline uint64_t fpvos_held_pack(const fpvos_held_word *w) {
    return (uint64_t)fpvos_held_air(w->air) | (uint64_t)((unsigned)w->mw & 0x1fffu) << 32 | (uint64_t)((unsigned)w->mhz & 63u) << 45 |
           (uint64_t)((unsigned)w->kept & 3u) << 51 | (uint64_t)(w->valid != 0) << 53;
}

static inline fpvos_held_word fpvos_held_unpack(uint64_t v) {
    fpvos_held_word w = { .valid = (int)(v >> 53 & 1u), .mw = (int)(v >> 32 & 0x1fffu), .mhz = (int)(v >> 45 & 63u), .kept = (int)(v >> 51 & 3u) };
    for (int i = 0; i < 4; i++) w.air[i] = (uint8_t)(v >> (24 - 8 * i));
    if (!fpvos_held_is_mw(w.mw)) w.valid = 0;
    return w;
}

/* The power for this air unit, 0: the word has none for it */
static inline int fpvos_held_power(const fpvos_held_word *w, const uint8_t air[4]) { return w->valid && !memcmp(w->air, air, 4u) ? w->mw : 0; }
/* The bandwidth, for whichever unit */
static inline int fpvos_held_width(const fpvos_held_word *w) { return fpvos_held_is_mhz(w->mhz) ? w->mhz : FPVOS_HELD_LEAST_MHZ; }

/* The receiver's own word: the air unit it is linked to */
#define FPVOS_HELD_LINKED (1ull << 32)

/* ---- a file ---- */

typedef struct {
    int value;  /* mW or MHz */
    int before; /* power: what an older version's list or kept file gave for this unit when this was written. 0: nothing */
    int page;   /* and what its page said, as mW or MHz. 0: nothing */
} fpvos_held;

#define FPVOS_HELD_TEXT 128
/* unit NULL: the bandwidth's */
static inline int fpvos_held_text(const fpvos_held *h, const char *unit, char *out, size_t cap) {
    char before[16] = "none", page[16] = "none";
    if (h->before) (void)snprintf(before, sizeof before, "%d", h->before);
    if (h->page) (void)snprintf(page, sizeof page, "%d", h->page);
    const int n = unit ? snprintf(out, cap, "fpvos-link 1\nunit=%s\npower=%d\nbefore=%s\npage=%s\nend\n", unit, h->value, before, page)
                       : snprintf(out, cap, "fpvos-link 1\nwidth=%d\npage=%s\nend\n", h->value, page);
    return n > 0 && (size_t)n < cap ? n : -1;
}

/* 1: this is such a file, byte for byte as fpvos_held_text() writes it, and this unit's */
static inline int fpvos_held_read(const char *text, size_t n, const char *unit, fpvos_held *h) {
    static const char *const keys[] = { "power=", "before=", "page=", "width=" };
    char same[FPVOS_HELD_TEXT];
    int got[4] = { 0 };
    if (n >= sizeof same || strlen(text) != n) return 0;
    for (int i = 0; i < 4; i++) {
        const char *at = strstr(text, keys[i]);
        if (at) (void)sscanf(at + strlen(keys[i]), "%6d", &got[i]);
    }
    const fpvos_held is = { .value = unit ? got[0] : got[3], .before = unit ? got[1] : 0, .page = got[2] };
    const int fits = unit ? fpvos_held_is_mw(is.value) && (!is.before || fpvos_held_is_mw(is.before)) && (!is.page || fpvos_held_is_mw(is.page))
                          : fpvos_held_is_mhz(is.value) && (!is.page || fpvos_held_is_mhz(is.page));
    if (!fits || fpvos_held_text(&is, unit, same, sizeof same) != (int)n || memcmp(same, text, n) != 0) return 0;
    *h = is;
    return 1;
}

/* ---- what older versions have written ---- */

enum { FPVOS_OLD_NONE, FPVOS_OLD_SURE, FPVOS_OLD_BAD }; /* nobody chose anything; this; cannot be told */
typedef struct { int is, value; } fpvos_old;

/* 1: every line is a setting, a comment or empty, and has its end. A byte that no text has is damage for the core, too (cfg_is_line() in tgc.c) */
static inline int fpvos_old_whole(const char *text, size_t n) {
    if (!n || strlen(text) != n || text[n - 1] != '\n') return 0;
    for (size_t i = 0; i < n; i++) {
        const unsigned char c = (unsigned char)text[i];
        if ((c < ' ' && c != '\t' && c != '\r' && c != '\n') || c >= 0xf8u) return 0;
    }
    for (const char *l = text; *l; l = strchr(l, '\n') + 1) {
        const size_t len = strcspn(l, "\n"), blank = strspn(l, " \t\r");
        if (blank < len && l[blank] != '#' && !memchr(l, '=', len)) return 0;
    }
    return 1;
}

/* The value of `key` in such a text. 1: there is exactly one, 0: none, -1: more, or one that is too long */
static inline int fpvos_old_value(const char *text, const char *key, char *out, size_t cap) {
    const size_t k = strlen(key);
    int n = 0;
    for (const char *l = text; *l; l += strcspn(l, "\n"), l += *l != 0) {
        if (strncmp(l, key, k) != 0 || l[k] != '=') continue;
        const size_t len = strcspn(l + k + 1, "\r\n");
        if (++n > 1 || len >= cap) return -1;
        memcpy(out, l + k + 1, len);
        out[len] = 0;
    }
    return n;
}

/* The page's words, also the first version's: "Keep", "25 mW", "100 mW", "Up to 100 mW". It never had more than this */
#define FPVOS_OLD_PAGE_MOST 500
static inline fpvos_old fpvos_old_power_word(const char *s) {
    const fpvos_old none = { FPVOS_OLD_NONE, 0 }, bad = { FPVOS_OLD_BAD, 0 };
    char same[24];
    if (!strcmp(s, "Keep")) return none;
    for (int i = 0; i < FPVOS_AIR_LEVELS && k_fpvos_air[i].mw <= FPVOS_OLD_PAGE_MOST; i++) {
        (void)snprintf(same, sizeof same, "Up to %d mW", k_fpvos_air[i].mw);
        const int up = i > 0 && !strcmp(s, same);
        if (up || !strcmp(s, same + 6)) return (fpvos_old){ FPVOS_OLD_SURE, k_fpvos_air[i].mw + up };
    }
    return bad;
}

static inline fpvos_old fpvos_old_width_word(const char *s) {
    char same[16];
    int mhz = 0;
    (void)sscanf(s, "%3d", &mhz);
    (void)snprintf(same, sizeof same, "%d MHz", mhz);
    return fpvos_held_is_mhz(mhz) && !strcmp(s, same) ? (fpvos_old){ FPVOS_OLD_SURE, mhz } : (fpvos_old){ FPVOS_OLD_BAD, 0 };
}

/* A number as a list's file has it, without the line's end. "": nothing was chosen */
static inline fpvos_old fpvos_old_number(const char *s) {
    char same[16];
    int mw = 0;
    if (!*s) return (fpvos_old){ FPVOS_OLD_NONE, 0 };
    (void)sscanf(s, "%6d", &mw);
    (void)snprintf(same, sizeof same, "%d", mw);
    return fpvos_held_is_mw(mw) && !strcmp(s, same) ? (fpvos_old){ FPVOS_OLD_SURE, mw } : (fpvos_old){ FPVOS_OLD_BAD, 0 };
}

/* An older version ran in between: another value than the one that was noted was chosen there. The lower one counts, once. 1: something is new */
static inline int fpvos_held_compare(fpvos_held *h, fpvos_old before, fpvos_old page) {
    int news = 0;
    if (before.is == FPVOS_OLD_SURE && before.value != h->before) {
        h->before = before.value;
        if (before.value < h->value) h->value = before.value;
        news = 1;
    }
    if (page.is == FPVOS_OLD_SURE && page.value != h->page) {
        h->page = page.value;
        if (page.value < h->value) h->value = page.value;
        news = 1;
    }
    return news;
}

#endif /* FPVOS_POWER_HELD_H */
