/*
 * fpvos_ui_settings.h — the menu of the fpvOS UI on top of the settings page: what a choice in the menu is there, and what
 * the page says in the menu. The page is the one place a setting is kept; hud.conf has only what the fpvOS UI alone has.
 *
 * Pure logic with no I/O or clock, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_UI_SETTINGS_H
#define FPVOS_UI_SETTINGS_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_air_set.h"
#include "fpvos_rate.h"
#include "fpvos_ui_air.h"
#include "fpvos_ui_menu.h"

#define FPVOS_UI_CMD_MODE    0x08u
#define FPVOS_UI_CMD_POWER   0x22u
#define FPVOS_UI_CMD_STANDBY 0x23u

/* The "HUD and menu" setting: is it the fpvOS one? `value`: up to its line's end. Automatic, and anything else, goes by the
 * goggles: it has run on the Goggles N3 only. */
static inline int fpvos_ui_wanted(const char *value, int n3) {
    const size_t n = strcspn(value, "\r\n");
    if (n == 5 && !memcmp(value, "fpvOS", 5)) return 1;
    if (n == 13 && !memcmp(value, "Reception HUD", 13)) return 0;
    return n3 != 0;
}

/* "key=value" pairs for the settings page */
#define FPVOS_UI_PAIRS 16
typedef struct { int n; char s[FPVOS_UI_PAIRS][48]; } fpvos_ui_pairs;

static inline void fpvos_ui_pair(fpvos_ui_pairs *p, const char *key, const char *value) {
    if (p->n < FPVOS_UI_PAIRS) snprintf(p->s[p->n++], sizeof p->s[0], "%s=%s", key, value);
}

/* What an air command of the menu is here */
enum { FPVOS_UI_TO_NOTHING, FPVOS_UI_TO_PAGE, FPVOS_UI_TO_VIDEO /* the video mode's file */, FPVOS_UI_TO_POWER /* the session */ };

typedef struct {
    fpvos_ui_pairs page;
    char     file[24]; /* TO_VIDEO: its line */
    int      mw;       /* TO_POWER */
} fpvos_ui_write;

static inline const char *fpvos_ui_label(const fpvos_choice *c, int32_t value) {
    for (; c->label; c++)
        if (c->value == value) return c->label;
    return NULL;
}

/* The menu's command (FPVOS_ACT_SEND) as a change of the page or of a list's file: their code sends it to the air unit */
static inline int fpvos_ui_send(const fpvos_ui_menu_act *a, fpvos_ui_write *w) {
    memset(w, 0, sizeof *w);
    uint32_t raw = 0;
    for (unsigned i = 0; i < a->len && i < 4u; i++) raw |= (uint32_t)a->data[i] << (8u * i);
    if (a->cmd == FPVOS_UI_CMD_MODE) {
        snprintf(w->file, sizeof w->file, "%ux%u@%u\n", (unsigned)(a->data[1] | a->data[2] << 8), (unsigned)(a->data[3] | a->data[4] << 8), (unsigned)a->data[5]);
        return FPVOS_UI_TO_VIDEO;
    }
    if (a->cmd == FPVOS_UI_CMD_POWER) {
        w->mw = (int)raw;
        return FPVOS_UI_TO_POWER;
    }
    if (a->cmd == FPVOS_UI_CMD_STANDBY) {
        fpvos_ui_pair(&w->page, TG_FPVOS_LOW_POWER_KEY, raw ? "1" : "0");
        return FPVOS_UI_TO_PAGE;
    }
    if (a->cmd == AR8030_CMD_STRIPS) {
        char t[8] = "Off";
        if (raw >= 2u && raw <= 4u) snprintf(t, sizeof t, "%u", (unsigned)raw);
        fpvos_ui_pair(&w->page, TG_FPVOS_STRIPS_KEY, t);
        return FPVOS_UI_TO_PAGE;
    }
    for (int i = 0; i < FPVOS_SETS; i++) {
        if (k_fpvos_set[i].cmd != a->cmd) continue;
        const int32_t v = i == FPVOS_SET_FOCUS ? a->data[1] : (int32_t)raw;
        const char *label = fpvos_ui_label(k_fpvos_set[i].choices, v);
        if (i == FPVOS_SET_WB && !label) { /* a temperature */
            char k[12];
            snprintf(k, sizeof k, "%d", (int)v);
            fpvos_ui_pair(&w->page, k_fpvos_set[i].key, "Temperature");
            fpvos_ui_pair(&w->page, TG_FPVOS_WB_KELVIN_KEY, k);
            return FPVOS_UI_TO_PAGE;
        }
        if (!label) return FPVOS_UI_TO_NOTHING;
        fpvos_ui_pair(&w->page, k_fpvos_set[i].key, label);
        return FPVOS_UI_TO_PAGE;
    }
    return FPVOS_UI_TO_NOTHING;
}

/* The rows that send no command: what changed from `before`. The bandwidth is the session's (fpvos_power_ours.h) */
static inline void fpvos_ui_rows_page(const int32_t before[FPVOS_ROW_COUNT], const int32_t now[FPVOS_ROW_COUNT], fpvos_ui_pairs *p) {
    char t[16];
    p->n = 0;
    if (now[FPVOS_ROW_MAX_MCS] != before[FPVOS_ROW_MAX_MCS]) { /* the menu's 0 is "no limit", its -1 MCS 0 */
        const int m = (int)now[FPVOS_ROW_MAX_MCS];
        if (m == 0) snprintf(t, sizeof t, "No limit");
        else snprintf(t, sizeof t, "MCS %d", m < 0 ? 0 : m);
        fpvos_ui_pair(p, TG_FPVOS_MAX_MCS_KEY, t);
    }
    if (now[FPVOS_ROW_PROFILE] != before[FPVOS_ROW_PROFILE])
        fpvos_ui_pair(p, TG_FPVOS_PROFILE_KEY, now[FPVOS_ROW_PROFILE] == FPVOS_PROFILE_LOW ? "Low latency" : now[FPVOS_ROW_PROFILE] == FPVOS_PROFILE_QUALITY ? "Quality" : "Balanced");
    if (now[FPVOS_ROW_SYNC] != before[FPVOS_ROW_SYNC]) fpvos_ui_pair(p, TG_FPVOS_SYNC_KEY, now[FPVOS_ROW_SYNC] ? "1" : "0");
}

static const uint8_t k_fpvos_ui_set_row[FPVOS_SETS] = {
    [FPVOS_SET_ROTATE] = FPVOS_ROW_ROTATE, [FPVOS_SET_SCENE] = FPVOS_ROW_SCENE, [FPVOS_SET_EV] = FPVOS_ROW_EV, [FPVOS_SET_WB] = FPVOS_ROW_WB,
    [FPVOS_SET_SATURATION] = FPVOS_ROW_SAT, [FPVOS_SET_CONTRAST] = FPVOS_ROW_CONTRAST, [FPVOS_SET_SHARPNESS] = FPVOS_ROW_SHARP,
    [FPVOS_SET_DNR] = FPVOS_ROW_DNR, [FPVOS_SET_FOCUS] = FPVOS_ROW_FOCUS, [FPVOS_SET_EXPOSURE] = FPVOS_ROW_MAX_EXP,
    [FPVOS_SET_FLICKER] = FPVOS_ROW_ANTIFLICKER, [FPVOS_SET_KBPS] = FPVOS_ROW_MAX_KBPS, [FPVOS_SET_STRATEGY] = FPVOS_ROW_STRATEGY,
};

/* What the page says, as their fpvos_setting_*() read it; width and power: what the session holds */
typedef struct {
    int     width, max_mcs /* -1: no limit */, profile, sync, strips /* 1: off */, power /* mW */, low_power;
    int32_t air[FPVOS_SETS];
} fpvos_ui_page;

/* The same as the menu has it: before every use of the menu */
static inline void fpvos_ui_page_want(const fpvos_ui_page *p, int32_t want[FPVOS_ROW_COUNT]) {
    want[FPVOS_ROW_WIDTH] = p->width;
    want[FPVOS_ROW_MAX_MCS] = p->max_mcs < 0 ? 0 : p->max_mcs == 0 ? -1 : p->max_mcs;
    want[FPVOS_ROW_PROFILE] = p->profile;
    want[FPVOS_ROW_SYNC] = !p->sync ? 0 : want[FPVOS_ROW_SYNC] == 2 ? 2 : 1; /* the page knows on and off; LEAD TIGHT is the menu's own */
    want[FPVOS_ROW_STRIPS] = p->strips;
    want[FPVOS_ROW_PWR] = p->power;
    want[FPVOS_ROW_STANDBY] = p->low_power != 0;
    for (int i = 0; i < FPVOS_SETS; i++) {
        const int row = k_fpvos_ui_set_row[i];
        if (row == FPVOS_ROW_MAX_KBPS || row == FPVOS_ROW_MAX_EXP || row == FPVOS_ROW_ANTIFLICKER || row == FPVOS_ROW_STRATEGY) want[row] = p->air[i];
    }
}

/* The camera's rows show what the air unit reports. One that does not report them has been sent the page's values. */
static inline void fpvos_ui_page_air(const fpvos_ui_page *p, fpvos_ui_air *a) {
    if (!a->have_info || a->have_settings) return;
    a->have_settings = 1;
    a->angle = p->air[FPVOS_SET_ROTATE] ? 2 : 0;
    a->scene = p->air[FPVOS_SET_SCENE];
    a->ev_x10 = p->air[FPVOS_SET_EV];
    a->awb = p->air[FPVOS_SET_WB];
    a->saturation = p->air[FPVOS_SET_SATURATION];
    a->contrast = p->air[FPVOS_SET_CONTRAST];
    a->sharpness = p->air[FPVOS_SET_SHARPNESS];
    a->dnr = p->air[FPVOS_SET_DNR];
    a->focus = p->air[FPVOS_SET_FOCUS];
    a->strategy = p->air[FPVOS_SET_STRATEGY];
}

/* Before fpvos_ui_menu_save(): what the page has is not kept a second time */
static inline void fpvos_ui_page_not_kept(int32_t want[FPVOS_ROW_COUNT]) {
    static const int row[] = { FPVOS_ROW_WIDTH, FPVOS_ROW_MAX_MCS, FPVOS_ROW_PROFILE, FPVOS_ROW_SYNC, FPVOS_ROW_MAX_KBPS, FPVOS_ROW_STRIPS,
                               FPVOS_ROW_MAX_EXP, FPVOS_ROW_ANTIFLICKER, FPVOS_ROW_STRATEGY, FPVOS_ROW_MODE, FPVOS_ROW_PWR, FPVOS_ROW_STANDBY };
    const int32_t sync = want[FPVOS_ROW_SYNC];
    for (unsigned i = 0; i < sizeof row / sizeof row[0]; i++) want[row[i]] = FPVOS_UI_MENU_UNSET;
    if (sync == 2) want[FPVOS_ROW_SYNC] = 2; /* LEAD TIGHT: the page has no word for it */
}

#endif /* FPVOS_UI_SETTINGS_H */
