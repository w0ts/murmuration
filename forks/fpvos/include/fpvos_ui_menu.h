/*
 * fpvos_ui_menu.h — the in-flight menu: which rows there are, what they show and what the buttons do.
 *
 * Behaves as the menu of kestrel-gnd (github.com/gehee/kestrel-gnd, GPL-3.0), the fpvOS receiver: two sides (goggles, air
 * unit), values as the air unit reports them. All of its tabs and rows are listed; the ones with nothing behind them here
 * are greyed out.
 *
 * Pure logic with no drawing, I/O or clock, for the host test. The caller locks.
 *
 * Parts of this file are ported from kestrel-gnd, the receiver of fpvOS (https://github.com/gehee/kestrel-gnd):
 * the tabs, rows and settings of ui/menu_rows.cpp.
 * Copyright (C) 2026 gehee and the kestrel-gnd contributors.
 * Those parts are free software under the GNU General Public License, version 3, as published by the Free
 * Software Foundation, and come WITHOUT ANY WARRANTY; see LICENSES/GPL-3.0-only.txt. Changed for this mod
 * since 2026-12-29.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only
 */
#ifndef FPVOS_UI_MENU_H
#define FPVOS_UI_MENU_H

#include <stddef.h>
#include <stdint.h>

#include "fpvos_ui_air.h"

#define FPVOS_UI_MENU_ROWS    32
#define FPVOS_UI_MENU_CHOICES 72
#define FPVOS_UI_MENU_ACTS    24
#define FPVOS_UI_MENU_UNSET   INT32_MIN
#define FPVOS_UI_MENU_SIDE_TABS 5

/* Channel Mode: the channel chosen is stayed on (fpvos_channels.h has AUTO and AUTO HOP only) */
#define FPVOS_UI_CH_FIXED 1

/* What the air unit and fpvDROID call a channel (12 in order of frequency), which is what the goggles show; one the list does
 * not have keeps the radio's index */
static inline int fpvos_ui_ch_number(int index) {
    static const int number[][2] = { { 23, 8 }, { 24, 9 }, { 25, 10 }, { 15, 11 } };
    for (unsigned i = 0u; i < sizeof number / sizeof number[0]; i++)
        if (number[i][0] == index) return number[i][1];
    return index;
}

typedef enum { FPVOS_KEY_UP, FPVOS_KEY_DOWN, FPVOS_KEY_LEFT, FPVOS_KEY_RIGHT, FPVOS_KEY_OK, FPVOS_KEY_BACK } fpvos_btn;
typedef enum { FPVOS_UI_MENU_CLOSED, FPVOS_UI_MENU_PICK, FPVOS_UI_MENU_BROWSE, FPVOS_UI_MENU_EDIT } fpvos_ui_menu_stage;
typedef enum { /* goggles */ FPVOS_TAB_HUD, FPVOS_TAB_DISPLAY, FPVOS_TAB_DVR, FPVOS_TAB_ALERTS, FPVOS_TAB_SYSTEM,
               /* air unit */ FPVOS_TAB_VIDEO, FPVOS_TAB_RADIO, FPVOS_TAB_SERIAL, FPVOS_TAB_INFO } fpvos_ui_menu_tab;

/* The rows that hold a choice. The first FPVOS_ROW_KEPT are kept on the goggles and sent again. Mode, power and standby
 * are kept too, once chosen: they then count before tinkerglass's settings. */
typedef enum {
    /* goggles */
    FPVOS_ROW_HUD, FPVOS_ROW_OSD, FPVOS_ROW_THEME, FPVOS_ROW_WIDTH, FPVOS_ROW_MAX_MCS, FPVOS_ROW_PROFILE, FPVOS_ROW_REC_ARM, FPVOS_ROW_CROSSHAIR, FPVOS_ROW_NO_SIGNAL,
    FPVOS_ROW_VOLTS, FPVOS_ROW_CLOCK, FPVOS_ROW_HUD_UP, FPVOS_ROW_HUD_INSET, FPVOS_ROW_HUD_SCALE, FPVOS_ROW_DEBUG, FPVOS_ROW_ALERT_LINK,
    FPVOS_ROW_ALERT_AIR, FPVOS_ROW_ALERT_GOGGLES, FPVOS_ROW_ALERT_REC, FPVOS_ROW_ALERT_KEY, FPVOS_ROW_ALERT_PAIR, FPVOS_ROW_ALERT_START,
    FPVOS_ROW_SOURCE, /* 0: the FPV stream, 1: the screen */
    FPVOS_ROW_PICTURE, /* percent */
    FPVOS_ROW_SYNC,    /* 1: the air unit's camera follows the screen (fpvos_lead.h), 2: LEAD TIGHT */
    FPVOS_ROW_DYNAMIC, /* Dynamic HUD: 0 off, 1 small, 2 medium, 3 extreme (fpvos_motion.h) */
    FPVOS_ROW_LICENCE, FPVOS_ROW_ZONE, /* fpvos_ui_region.h; the zone is kept by its name */
    FPVOS_ROW_AREA, FPVOS_ROW_COUNTRY,  /* the zone's: not kept */
    /* camera and encoder: sent once, kept here and sent again to an air unit that reports another value */
    FPVOS_ROW_MAX_KBPS, FPVOS_ROW_STRIPS, FPVOS_ROW_MAX_EXP, FPVOS_ROW_ANTIFLICKER, FPVOS_ROW_ROTATE, FPVOS_ROW_SCENE,
    FPVOS_ROW_EV, FPVOS_ROW_WB, FPVOS_ROW_SAT, FPVOS_ROW_CONTRAST, FPVOS_ROW_SHARP, FPVOS_ROW_DNR, FPVOS_ROW_FOCUS,
    FPVOS_ROW_STRATEGY,
    FPVOS_ROW_KEPT,
    /* kept by the air unit itself */
    FPVOS_ROW_MODE = FPVOS_ROW_KEPT, FPVOS_ROW_ASPECT, FPVOS_ROW_PWR_MODE, FPVOS_ROW_PWR, FPVOS_ROW_STANDBY,
    FPVOS_ROW_CHANNEL, FPVOS_ROW_CHANNEL_MODE, FPVOS_ROW_BIND, FPVOS_ROW_SEARCH, FPVOS_ROW_RECORD, FPVOS_ROW_STATS,
    FPVOS_ROW_COUNT,
    FPVOS_ROW_NONE = -1
} fpvos_ui_menu_set;

/* What the menu asks of its owner */
typedef enum { FPVOS_ACT_SEND, FPVOS_ACT_BIND, FPVOS_ACT_MOVE, FPVOS_ACT_SAVE, FPVOS_ACT_SEARCH, FPVOS_ACT_RECORD, FPVOS_ACT_CH_MODE } fpvos_act_type;
typedef struct {
    uint8_t type, cmd, len, data[6]; /* SEND: an air command */
    int     shown;                   /* power: the value on the screen when it was chosen, mW */
    int     channel;                 /* MOVE; CH_MODE: FPVOS_CH_AUTO, FPVOS_CH_HOP or FPVOS_UI_CH_FIXED */
} fpvos_ui_menu_act;

typedef struct {
    int  id; /* fpvos_ui_menu_set, or FPVOS_ROW_NONE for a heading or a reading */
    int  heading, disabled, editable, action;
    char name[24], value[48];
    const char *reason; /* why it is disabled, or how it goes; NULL */
    const char *help;   /* what the row does, or NULL */
} fpvos_ui_menu_row;

typedef struct {
    int     n, current; /* current: the index of the value in force, -1: not known or not listed */
    int32_t value[FPVOS_UI_MENU_CHOICES];
    char    label[FPVOS_UI_MENU_CHOICES][24];
} fpvos_ui_menu_choices;

/* fpvos_fc_why() */
enum { FPVOS_FC_DISARMED, FPVOS_FC_ARMED, FPVOS_FC_SILENT, FPVOS_FC_NO_LIST, FPVOS_FC_LIST_ONCE, FPVOS_FC_NO_ARM };

/* What the goggles know; the owner sets it before each use. */
typedef struct {
    int linked, can_send, binding, armed;
    int bind_s;     /* the pairing window's seconds left */
    int bind_state; /* FPVOS_BIND_* (fpvos_bind.h): a result is shown for a moment */
    int bind_armed; /* armed, or armed until the link was lost a moment ago: no pairing window is opened */
    int no_buzzer; /* DJI's buzzer was not found */
    int recording;                      /* a recording is being written */
    const char *folder;                 /* where recordings go, or NULL */
    int free_mb;                        /* room left there, -1: not known */
    int searching;                      /* the number of the channel a search is listening on, 0: none */
    int channel;                        /* the one in use */
    int channel_mode;                   /* FPVOS_UI_CH_FIXED, FPVOS_CH_AUTO or FPVOS_CH_HOP */
    int width_mhz;                      /* the link's, 0: not known */
    const uint8_t *channels;            /* the ones it can move to */
    const uint16_t *mhz;
    int channel_count;
    const fpvos_ui_air *air;
    int strips_failed; /* a number of strips that is not tried again, 0: none */
    int power;         /* mW, as the session holds it for this air unit, 0: not known */
    const char *power_is, *width_is; /* how the last choice went, NULL: nothing to say */
    int fc_why, channel_held, width_held; /* FPVOS_FC_*; 1: the channel, or the bandwidth, stays for that */
} fpvos_ui_menu_world;

typedef struct {
    fpvos_ui_menu_stage stage;
    int     side;          /* 0: goggles, 1: air unit */
    int     tab[2];        /* the tab of each side, kept */
    int     row, choice;   /* choice: the one shown while editing */
    int32_t before;        /* a live row being edited: the value BACK puts back */
    int     was_armed;
    int32_t want[FPVOS_ROW_COUNT];
    int     resent;        /* the kept values went to this link's air unit */
    int     width_default; /* Max Bandwidth until one is chosen here */
    int     source_default; /* DVR Source until one is chosen here: tinkerglass's Recorder setting */
    int     stats_open;     /* fpvOS's Stats screen, over the menu: it takes the keys */
    int     stats_window;   /* its time span, fpvos_ui_stats_window_s() */
    fpvos_ui_menu_act act[FPVOS_UI_MENU_ACTS];
    unsigned act_head, act_tail;
} fpvos_ui_menu;

void fpvos_ui_menu_init(fpvos_ui_menu *m);
/* The tabs of a side as they are now. Returns how many. */
int  fpvos_ui_menu_tabs(const fpvos_ui_menu *m, const fpvos_ui_menu_world *w, int side, int out[FPVOS_UI_MENU_SIDE_TABS]);
int  fpvos_ui_menu_rows(const fpvos_ui_menu *m, const fpvos_ui_menu_world *w, int tab, fpvos_ui_menu_row out[FPVOS_UI_MENU_ROWS]);
void fpvos_ui_menu_list(const fpvos_ui_menu *m, const fpvos_ui_menu_world *w, int id, fpvos_ui_menu_choices *out);
const char *fpvos_ui_menu_tab_name(int tab);
void fpvos_ui_menu_key(fpvos_ui_menu *m, const fpvos_ui_menu_world *w, fpvos_btn key);
/* Closes it; a value only tried out goes back */
void fpvos_ui_menu_close(fpvos_ui_menu *m, const fpvos_ui_menu_world *w);
/* 1: the row changes the screen while its values are stepped through, before OK */
int  fpvos_ui_menu_live(int id);
/* About once a second: closes on arming, and brings a newly linked air unit to the kept values. */
void fpvos_ui_menu_tick(fpvos_ui_menu *m, const fpvos_ui_menu_world *w);
/* 1 and the next thing to do, or 0 */
int  fpvos_ui_menu_take(fpvos_ui_menu *m, fpvos_ui_menu_act *out);
/* "key=value" lines of the kept values. save returns the length, or -1 if it does not fit. */
int  fpvos_ui_menu_save(const fpvos_ui_menu *m, char *out, size_t cap);
void fpvos_ui_menu_load(fpvos_ui_menu *m, const char *text);

#endif /* FPVOS_UI_MENU_H */
