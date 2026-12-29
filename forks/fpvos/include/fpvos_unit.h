/*
 * fpvos_unit.h — settings that belong to one air unit: its video mode, its camera's settings and its power, as with fpvOS's own receiver.
 *
 * The settings page has one value for each, and so have the lists "Air unit power" and "Video mode" (a file each). They are those of the air
 * unit that was linked last. When another one links, they are put away under that one's address, and replaced by the new one's: what was put
 * away for it, or the defaults. Never the other unit's: one of them may be mounted upside down.
 *
 * A mark says whose values the page holds. While they are exchanged it names both, for the goggles can be switched off at any time: then
 * the page may be half changed, and is written again without being put away.
 *
 * Pure logic with no I/O, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_UNIT_H
#define FPVOS_UNIT_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "tg_fpvos_contract.h"

#define FPVOS_UNIT_VALUE 24u

/* The settings on the page, and mod.json's defaults for them */
static const struct { const char *key, *usual; } k_fpvos_unit[] = {
    { TG_FPVOS_ROTATE_KEY, "Off" },      { TG_FPVOS_SCENE_KEY, "Race" },     { TG_FPVOS_EV_KEY, "0" },
    { TG_FPVOS_WB_KEY, "Auto" },         { TG_FPVOS_WB_KELVIN_KEY, "5500" },
    { TG_FPVOS_SATURATION_KEY, "Auto" }, { TG_FPVOS_CONTRAST_KEY, "Auto" },  { TG_FPVOS_SHARPNESS_KEY, "Auto" },
    { TG_FPVOS_DNR_KEY, "Auto" },       { TG_FPVOS_FOCUS_KEY, "Auto" },
};
#define FPVOS_UNIT_KEYS (sizeof k_fpvos_unit / sizeof k_fpvos_unit[0])
/* The lists' files */
static const char *const k_fpvos_unit_file[] = { TG_FPVOS_POWER_FILE, TG_FPVOS_VIDEO_FILE };
#define FPVOS_UNIT_FILES (sizeof k_fpvos_unit_file / sizeof k_fpvos_unit_file[0])

typedef struct {
    char value[FPVOS_UNIT_KEYS][FPVOS_UNIT_VALUE];
    char file[FPVOS_UNIT_FILES][FPVOS_UNIT_VALUE]; /* "": nothing was chosen */
} fpvos_unit;

typedef struct {
    int     known, changing; /* the page is `air`'s; it is being changed to `next`'s */
    uint8_t air[4], next[4];
} fpvos_unit_mark;

/* Nothing to do; the page is this unit's from now on, as it is; put the page away and get this unit's; only get them */
enum { FPVOS_UNIT_SAME, FPVOS_UNIT_TAKE, FPVOS_UNIT_SWAP, FPVOS_UNIT_LOAD };

static inline int fpvos_unit_step(const fpvos_unit_mark *m, const uint8_t air[4]) {
    if (m->changing) return FPVOS_UNIT_LOAD;
    if (!m->known) return FPVOS_UNIT_TAKE;
    return memcmp(m->air, air, 4u) ? FPVOS_UNIT_SWAP : FPVOS_UNIT_SAME;
}

static inline void fpvos_unit_name(const uint8_t air[4], char out[9]) {
    (void)snprintf(out, 9u, "%02x%02x%02x%02x", air[0], air[1], air[2], air[3]);
}

static inline int fpvos_unit_mark_text(const fpvos_unit_mark *m, char *out, size_t cap) {
    char a[9], b[9];
    fpvos_unit_name(m->air, a);
    fpvos_unit_name(m->next, b);
    const int n = snprintf(out, cap, "%s%s%s\n", a, m->changing ? " " : "", m->changing ? b : "");
    return n > 0 && (size_t)n < cap ? n : -1;
}

/* Anything else is as if there were no mark */
static inline void fpvos_unit_mark_read(fpvos_unit_mark *m, const char *s) {
    unsigned a[4], b[4];
    memset(m, 0, sizeof *m);
    const int n = sscanf(s, "%2x%2x%2x%2x %2x%2x%2x%2x", &a[0], &a[1], &a[2], &a[3], &b[0], &b[1], &b[2], &b[3]);
    if (n < 4) return;
    m->known = 1;
    m->changing = n > 4;
    for (int i = 0; i < 4; i++) {
        m->air[i] = (uint8_t)a[i];
        m->next[i] = n == 8 ? (uint8_t)b[i] : 0u;
    }
}

static inline void fpvos_unit_usual(fpvos_unit *u) {
    memset(u->file, 0, sizeof u->file);
    for (size_t i = 0; i < FPVOS_UNIT_KEYS; i++) (void)snprintf(u->value[i], FPVOS_UNIT_VALUE, "%s", k_fpvos_unit[i].usual);
}

/* One line of the settings file, or of a unit's own */
static inline void fpvos_unit_line(fpvos_unit *u, const char *line) {
    const char *v = strchr(line, '=');
    if (!v) return;
    const size_t k = (size_t)(v++ - line), n = strcspn(v, "\r\n");
    if (!n || n >= FPVOS_UNIT_VALUE) return;
    for (size_t i = 0; i < FPVOS_UNIT_KEYS + FPVOS_UNIT_FILES; i++) {
        const char *key = i < FPVOS_UNIT_KEYS ? k_fpvos_unit[i].key : k_fpvos_unit_file[i - FPVOS_UNIT_KEYS];
        char *to = i < FPVOS_UNIT_KEYS ? u->value[i] : u->file[i - FPVOS_UNIT_KEYS];
        if (strlen(key) != k || memcmp(key, line, k) != 0) continue;
        memcpy(to, v, n);
        to[n] = 0;
    }
}

/* One "key=value" of it, without a line's end: for the file, and for `tgd config set` */
static inline int fpvos_unit_pair(const fpvos_unit *u, size_t i, char *out, size_t cap) {
    const int n = snprintf(out, cap, "%s=%s", k_fpvos_unit[i].key, u->value[i]);
    return n > 0 && (size_t)n < cap ? n : -1;
}

#endif /* FPVOS_UNIT_H */
