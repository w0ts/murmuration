/*
 * channels.c — the channel list: what the menu and the FPVOS row in Select Aircraft open.
 *
 * As in fpvOS: AUTO, AUTO HOP, or one channel to stay on (fpvos_channels.h). What is picked is kept, and a session that runs takes the link
 * there by itself; else one starts. An air unit begins on 5839 MHz whatever is picked. `channels --last` starts a session without the list,
 * `channels --pair` pairs: a row of its own on the mod's page. `channels --power` and `channels --video` list the air unit's power and
 * its video modes, by what the last one that was linked can do, `channels --width` the bandwidth. `channels --look N` has no list either: it listens whether the paired air unit
 * is on (fpvos_probe.h), for another program.
 * Goggles that do not transmit (TG_S2DSP_TX_LIVE 0) cannot pair: there that row only says so.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_air.h"
#include "fpvos_analog.h"
#include "fpvos_by_home.h"
#include "fpvos_channels.h"
#include "fpvos_power_say.h"
#include "fpvos_region.h"
#include "fpvos_session.h"
#include "fpvos_video.h"
#include "tg_contract.h"
#include "tg_fpvos_contract.h"
#include "tg_status.h"
#include "tg_ui.h"
#include "tgc.h"

#define STOP_WAIT_S 60
#define FPVOS_ROWS  20 /* in a list for the air unit, at most */
_Static_assert(FPVOS_ROWS >= FPVOS_VIDEOS && FPVOS_ROWS >= FPVOS_AIR_LEVELS, "they fit");
#define NOTE_WAIT_S 5

enum { DO_NOTHING = 0, DO_WATCH, DO_PAIR };

static char g_data[256], g_run[256], g_lock[320], g_leave[320], g_status[320], g_channel[320];

static int runs(void) { return fpvos_lock_held(g_lock); } /* or a look for the air unit has the radio */

/* The air unit's picture is there */
static int linked(void) {
    static struct stat last;
    static tg_status s;
    return tg_status_load(g_status, &last, &s) >= 0 && tg_status_writer_alive(&s) && s.tone == TG_TONE_GREEN;
}

/* What Home says too, in one line. A failure stays there until the next session. */
static const char *status_text(int on) {
    static char text[2 * TG_STATUS_TEXT + 8];
    static struct stat last;
    static tg_status s;
    if (tg_status_load(g_status, &last, &s) < 0 || !tg_status_writer_alive(&s)) return on ? "Starting" : "Off";
    if (s.tone != TG_TONE_RED) return s.detail;
    snprintf(text, sizeof text, "%s  ·  %s", s.value, s.detail);
    return text;
}

/* Pick a channel, FPVOS_CH_AUTO or _HOP: DO_WATCH, and it in *ch. The status, the readings and "on air" are as in the Analog mod's list. */
static int list(tg_ui *ui, int *ch) {
    int sel = 0;
    for (;;) {
        const int on = runs(), there = on ? fpvos_ch_file(g_channel) : -1, up = on && linked(); /* where the link is */
        int pick[2 + FPVOS_NCH + 2] = { 0 }, n = 0;
        char label[FPVOS_NCH][24], now[24];
        tg_ui_item it[2 + FPVOS_NCH + 2];
        memset(it, 0, sizeof it);
        it[n++] = (tg_ui_item){ .label = "The air unit's channel", .kind = TG_ITEM_HEADER };
        pick[n] = FPVOS_CH_AUTO;
        it[n++] = (tg_ui_item){ .label = "AUTO   the quietest, chosen once", .kind = TG_ITEM_ACTION };
        pick[n] = FPVOS_CH_HOP;
        it[n++] = (tg_ui_item){ .label = "AUTO HOP   the air unit changes as it needs", .kind = TG_ITEM_ACTION };
        it[n++] = (tg_ui_item){ .label = "Stay on one", .kind = TG_ITEM_HEADER };
        for (int i = 0; i < FPVOS_NCH; i++) {
            snprintf(label[i], sizeof label[i], "%d MHz", FPVOS_CH[i].mhz);
            pick[n] = FPVOS_CH[i].index;
            it[n++] = (tg_ui_item){ .label = label[i], .kind = TG_ITEM_ACTION };
        }
        for (int i = 0; i < n; i++) {
            if (it[i].kind != TG_ITEM_ACTION) continue;
            if (pick[i] == *ch) it[i].tag = "chosen";
            if (up && pick[i] > 0 && pick[i] == there) it[i].tag = "on air";
            if (!sel && pick[i] == *ch) sel = i;
        }

        if (there > 0) snprintf(now, sizeof now, "%d MHz", fpvos_ch_mhz(there));
        else if (*ch > 0) snprintf(now, sizeof now, "%d MHz", fpvos_ch_mhz(*ch));
        else snprintf(now, sizeof now, "%s", *ch == FPVOS_CH_HOP ? "AUTO HOP" : "AUTO");
        const uint32_t dot = on ? TG_UI_DOT_GREEN : TG_UI_DOT_GREY;
        const tg_ui_tab tab = { .label = "Channels", .icon = TG_ICON_PICTURE, .dot = on ? TG_UI_DOT_GREEN : 0 };
        const tg_ui_line live[2] = { { .label = "Mode", .value = on ? "fpvOS" : "O4", .dot = dot },
                                     { .label = "Channel", .value = now, .dot = dot } };
        const tg_ui_screen s = { .tabs = &tab, .ntabs = 1, .focus = 1,
                                 .head = { .title = "fpvOS channels", .status = status_text(on) },
                                 .live = live, .nlive = 2, .items = it, .n = n, .sel = sel, .hint = "BACK  close" };
        (void)tg_ui_load_palette(ui);
        tg_ui_pane(ui, &s);
        tg_ui_present(ui);
        const int k = tg_ui_key(ui, 1000);
        if (k == TG_UI_BACK || k == TG_UI_EXIT) return DO_NOTHING;
        if (k == TG_UI_UP) sel = tg_ui_move(it, n, sel, -1);
        if (k == TG_UI_DOWN) sel = tg_ui_move(it, n, sel, 1);
        if (k != TG_UI_OK || it[sel].kind != TG_ITEM_ACTION) continue;
        *ch = pick[sel];
        return DO_WATCH;
    }
}

/* Line `n` of a file, from 1 on; "" if there is none */
static void read_line(const char *path, int n, char *out, int cap) {
    FILE *f = fopen(path, "re");
    int there = f != NULL;
    while (there && n-- > 0) there = fgets(out, cap, f) != NULL;
    if (!there) out[0] = 0;
    if (f) fclose(f);
}

/* What a list for the air unit has: the labels, the row that is set, -1: none */
typedef struct {
    const char *title, *tab, *status;
    char        label[FPVOS_ROWS][24];
    int         n, is;
    int         ends; /* the cursor stops at both ends */
} choices;

/* The cursor, one row on, where a list ends at both ends: below the header at 0, and at the last of `n` */
static int stops(int sel, int by, int n) {
    const int to = sel + by;
    return to < 1 || to >= n ? sel : to;
}

/* Shows it for a second at most, or until a key. Returns the row that was chosen, -1: none, -2: it is to be closed */
static int choose(tg_ui *ui, const choices *c, const char *model, int *sel) {
    tg_ui_item it[FPVOS_ROWS + 1];
    int n = 0;
    memset(it, 0, sizeof it);
    it[n++] = (tg_ui_item){ .label = model[0] ? model : "Not linked yet: more may follow", .kind = TG_ITEM_HEADER };
    for (int i = 0; i < c->n; i++) it[n++] = (tg_ui_item){ .label = c->label[i], .kind = TG_ITEM_ACTION, .tag = i == c->is ? "set" : NULL };
    if (!c->n) *sel = 0;
    else if (!*sel || *sel >= n) *sel = 1 + (c->is > 0 ? c->is : 0);
    const int on = runs();
    const uint32_t dot = on ? TG_UI_DOT_GREEN : TG_UI_DOT_GREY;
    const tg_ui_tab tab = { .label = c->tab, .icon = TG_ICON_PICTURE, .dot = on ? TG_UI_DOT_GREEN : 0 };
    const tg_ui_line live[1] = { { .label = "Mode", .value = on ? "fpvOS" : "O4", .dot = dot } };
    const tg_ui_screen s = { .tabs = &tab, .ntabs = 1, .focus = 1, .head = { .title = c->title, .status = c->status },
                             .live = live, .nlive = 1, .items = it, .n = n, .sel = *sel, .hint = "BACK  close" };
    (void)tg_ui_load_palette(ui);
    tg_ui_pane(ui, &s);
    tg_ui_present(ui);
    const int key = tg_ui_key(ui, 1000);
    if (key == TG_UI_BACK || key == TG_UI_EXIT) return -2;
    if (key == TG_UI_UP || key == TG_UI_DOWN) {
        const int by = key == TG_UI_UP ? -1 : 1;
        *sel = c->ends ? stops(*sel, by, n) : tg_ui_move(it, n, *sel, by);
    }
    return key == TG_UI_OK && *sel >= 1 ? *sel - 1 : -1;
}

/* fpvOS's run folder, for the session's socket */
int fpvos_run_file(char *out, size_t cap, const char *name) {
    const int n = snprintf(out, cap, "%s/%s", g_run, name);
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

#define SAY_LOOK_MS 300  /* so long the list waits for an answer before it is drawn */
#define SAY_SHOWN_MS 5000 /* and so long it says why there was none */
static fpvos_say g_say;   /* the last choice */
static int64_t g_said_ms;

static int64_t now_ms(void) {
    struct timespec t;
    return clock_gettime(CLOCK_MONOTONIC, &t) == 0 ? (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000 : 0;
}

static int say_wait(fpvos_say *s) {
    const int64_t until = now_ms() + SAY_LOOK_MS;
    while (fpvos_say_runs(s) && now_ms() < until) {
        (void)fpvos_say_step(s, now_ms());
        if (fpvos_say_runs(s)) (void)usleep(5000);
    }
    return s->is;
}

/* A choice, over the value that was on the screen */
static void power_pick(const fpvos_state *st, int mw) {
    fpvos_ask a = { .what = FPVOS_ASK_POWER, .shown = st->mw, .wanted = mw };
    memcpy(a.air, st->air, 4u);
    g_said_ms = now_ms();
    fpvos_say_begin(&g_say, &a, g_said_ms);
}

/* The bandwidth is every air unit's */
static void width_pick(const fpvos_state *st, int mhz) {
    const fpvos_ask a = { .what = FPVOS_ASK_WIDTH, .shown = st->mhz, .wanted = mhz };
    g_said_ms = now_ms();
    fpvos_say_begin(&g_say, &a, g_said_ms);
}

/* NULL: nothing to say about it */
static const char *held_said(int kept) {
    const int is = say_wait(&g_say);
    if (fpvos_say_runs(&g_say) || now_ms() - g_said_ms < SAY_SHOWN_MS) {
        const char *text = fpvos_say_text(is);
        if (text) return text;
    }
    return kept == 1 ? fpvos_say_text(FPVOS_SAY_TAKEN) : kept == 3 ? fpvos_say_text(FPVOS_SAY_NOT_SAVED) : NULL;
}

/* What the session holds. 0: it says nothing, and *c why */
static int held_look(choices *c, fpvos_state *st) {
    fpvos_say get = { 0 };
    const fpvos_ask ask = { .what = FPVOS_ASK_GET };
    fpvos_say_begin(&get, &ask, now_ms());
    const int is = say_wait(&get);
    fpvos_say_end(&get);
    memset(st, 0, sizeof *st);
    if (is != FPVOS_SAY_SAVED) {
        c->status = fpvos_say_text(is == FPVOS_SAY_NOBODY ? is : FPVOS_SAY_NOT_TAKEN);
        return 0;
    }
    *st = get.state;
    return 1;
}

/* What the list shows now: the session holds the power, the unit's note says which there are */
static void power_look(choices *c, fpvos_state *st, fpvos_air_choice k[FPVOS_AIR_LEVELS], const fpvos_region *here, char *model, size_t cap) {
    char vtx[320], line[128] = "";
    int fine, pwr400;
    const char *said = held_said(st->mw_kept);
    *c = (choices){ .title = "Air unit power", .tab = "Power", .is = -1, .ends = 1 };
    model[0] = 0;
    if (!held_look(c, st)) return;
    if (st->unit == FPVOS_UNIT_NONE) {
        c->status = fpvos_say_text(FPVOS_SAY_NO_UNIT);
        return;
    }
    if (fpvos_run_file(vtx, sizeof vtx, TG_FPVOS_VTX_FILE) == 0) read_line(vtx, 1, line, sizeof line);
    fpvos_air_noted(line, &fine, &pwr400, model, cap);
    c->status = said ? said : here->mw < 200 ? "Region limit" : "When armed, as much as the link needs";
    c->n = fpvos_region_offer(k, fpvos_air_offer(model, fine, pwr400, k), here);
    c->is = fpvos_air_chosen(k, c->n, st->mw);
    for (int i = 0; i < c->n; i++)
        snprintf(c->label[i], sizeof c->label[i], "%s%d %s", i ? "Up to " : "", k[i].mw < 1000 ? k[i].mw : k[i].mw / 1000, k[i].mw < 1000 ? "mW" : "W");
}

static const int k_width[] = { 5, 10, 20, 40 };

/* The same for the bandwidth, which can be chosen before an air unit has linked */
static void width_look(choices *c, fpvos_state *st) {
    const char *said = held_said(st->mhz_kept);
    *c = (choices){ .title = "Max bandwidth", .tab = "Bandwidth", .is = -1 };
    if (!held_look(c, st)) return;
    c->status = said ? said : "Wider: less range";
    for (size_t i = 0; i < sizeof k_width / sizeof k_width[0]; i++) {
        if (k_width[i] == st->mhz) c->is = c->n;
        snprintf(c->label[c->n++], sizeof c->label[0], "%d MHz", k_width[i]);
    }
}

static int width(tg_ui *ui) {
    int sel = 0;
    fpvos_state st = { 0 };
    for (;;) {
        choices c;
        width_look(&c, &st);
        const int got = choose(ui, &c, "All air units", &sel);
        if (got == -2) break;
        if (got >= 0 && got < c.n) width_pick(&st, k_width[got]);
    }
    if (fpvos_say_runs(&g_say)) (void)say_wait(&g_say);
    fpvos_say_end(&g_say);
    return 0;
}

/* The air unit's power. The session has it: nothing here writes a file */
static int power(tg_ui *ui) {
    char model[80], cc[4], hand[320];
    int sel = 0;
    fpvos_state st = { 0 };
    snprintf(hand, sizeof hand, "%s/" FPVOS_REGION_FILE, g_data);
    (void)fpvos_region_read(TG_PATH_RADIO_CALIBRATION "/cp_nvram.bin", cc);
    const fpvos_region here = fpvos_region_here(cc, hand);
    for (;;) {
        fpvos_air_choice k[FPVOS_AIR_LEVELS];
        choices c;
        power_look(&c, &st, k, &here, model, sizeof model);
        const int got = choose(ui, &c, model, &sel);
        if (got == -2) break;
        if (got >= 0 && got < c.n) power_pick(&st, k[got].power);
    }
    if (fpvos_say_runs(&g_say)) (void)say_wait(&g_say);
    fpvos_say_end(&g_say);
    return 0;
}

/* Its video mode, of those it has. A running session changes to it, but not while armed */
static int video(tg_ui *ui, const char *run) {
    char vtx[320], file[320], line[128], model[80];
    int fine, pwr400, sel = 0, row[FPVOS_ROWS];
    snprintf(vtx, sizeof vtx, "%s/" TG_FPVOS_VTX_FILE, run);
    snprintf(file, sizeof file, "%s/" TG_FPVOS_VIDEO_FILE, g_data);
    for (;;) {
        choices c = { .title = "Video mode", .tab = "Video", .status = "The picture is gone for some seconds. Not while armed", .is = -1 };
        read_line(vtx, 1, line, sizeof line);
        fpvos_air_noted(line, &fine, &pwr400, model, sizeof model);
        read_line(vtx, 2, line, sizeof line);
        uint32_t has = (uint32_t)strtoul(line, NULL, 16);
        read_line(file, 1, line, sizeof line);
        const int set = fpvos_video_parse(line, strcspn(line, "\r\n")), is = set < 0 ? FPVOS_VIDEO_DEFAULT : set;
        if (!model[0]) has = 1u << is | 1u << FPVOS_VIDEO_DEFAULT | 1u << FPVOS_VIDEO_720; /* what it has is not known yet */
        for (int i = 0; i < FPVOS_VIDEOS; i++) {
            if (!(has >> i & 1u)) continue;
            if (i == is) c.is = c.n;
            row[c.n] = i;
            snprintf(c.label[c.n++], sizeof c.label[0], "%s", k_fpvos_video[i].label);
        }
        const int got = choose(ui, &c, model, &sel);
        if (got == -2) return 0;
        if (got < 0) continue;
        const ar8030_picture_mode *m = &k_fpvos_video[row[got]].ask;
        snprintf(line, sizeof line, "%ux%u@%u\n", m->width, m->height, m->fps);
        if (tgc_write_str(file, line) != 0) return 1;
    }
}

/* Pairing is answering the air unit: without transmit, only say so. The row is in mod.json, the same for all goggles. */
static void refuse_pairing(tg_ui *ui) {
    (void)tg_ui_load_palette(ui);
    tg_ui_message(ui, "Pairing is not available", "fpvOS does not transmit on these goggles yet");
    tg_ui_present(ui);
    for (int i = 0; i < NOTE_WAIT_S * 10; i++) {
        const int k = tg_ui_key(ui, 100);
        if (k == TG_UI_BACK || k == TG_UI_EXIT) return;
    }
}

/* End the running session: 0 once it has given the radio back. */
static int stop_session(tg_ui *ui) {
    if (!runs()) return 0;
    if (tgc_write_str(g_leave, "1\n") != 0) return -1;
    if (ui) {
        tg_ui_message(ui, "Stopping fpvOS", "The radio goes back to O4");
        tg_ui_present(ui);
    }
    for (int i = 0; i < STOP_WAIT_S * 10; i++) {
        if (!runs()) return 0;
        if (ui) { if (tg_ui_key(ui, 100) == TG_UI_EXIT) return -1; }
        else usleep(100000);
    }
    return -1;
}

/* A popup over whatever is on the screen. The menu that started this may still be closing: tried again for a while. */
static tg_ui *popup(const char *app) {
    tg_ui *ui = NULL;
    for (int i = 0; i < 4 && !ui; i++) {
        if (i) usleep(300000);
        ui = tg_ui_open_popup(app);
    }
    if (ui) {
        tg_ui_key_sounds(ui);
        (void)tg_ui_load_palette(ui);
    }
    return ui;
}

static void note(tg_ui *ui, const char *title, const char *text) {
    tg_ui_message(ui, title, text);
    tg_ui_present(ui);
    for (int i = 0; i < NOTE_WAIT_S * 10; i++) {
        const int k = tg_ui_key(ui, 100);
        if (k == TG_UI_OK || k == TG_UI_BACK || k == TG_UI_EXIT) return;
    }
}

/* Another mod that has the radio and cannot be asked for it here, NULL: none */
static const char *other_mod(void) {
    if (fpvos_lock_held(TG_PATH_RUN "/" TG_FPVOS_OPEN_OFDM_LOCK)) return "OpenOFDM has the radio";
    if (fpvos_lock_held(TG_PATH_RUN "/" TG_FPVOS_RAVEN_LOCK) || fpvos_lock_held(TG_FPVOS_RAVEN_STANDALONE_LOCK)) return "Raven has the radio";
    return NULL;
}

/* Home, and our row there, say why there is no session: this program is gone by then. It stays until the next start */
static void refused(const char *why) {
    char text[200];
    if (runs()) return; /* the status is that one's */
    snprintf(text, sizeof text, "tone=red\nvalue=Not started\ndetail=%s\nshort=Failed\npill=picture red -\n", why);
    if (tg_status_store(g_status, text) != 0) fprintf(stderr, "channels: %s: not started: %s\n", g_status, why);
}

/* In the version's folder, or in the module's on /data (tgd says which one runs); on the N3 the flat one */
static const char *view_program(char *out, size_t n) {
    char at[TGC_PATH_MAX];
    const char *bin = TG_PATHS_VIEW_BIN;
    if (bin[0] == '/') snprintf(out, n, "%s", bin);
    else tgc_path(out, n, tgc_installed(at, sizeof at, "mods/fpvos/" TG_PATHS_VIEW_BIN));
    return out;
}

/* It did not become fpvos_view */
static int no_program(const char *bin) {
    fprintf(stderr, "channels: %s: %s\n", bin, strerror(errno));
    refused(errno == ENOENT ? "Plugin fpvOS incomplete" : "Program does not start");
    return 127;
}

/* Before a session: Analog is stopped if the pilot agrees, and has given the radio back when this returns 1. 0: no session */
static int radio_ready(void) {
    const char *other = other_mod(), *error = "Cannot tell whether Analog has the radio";
    int state = fpvos_analog_state(TG_PATH_ANALOG_DIR), ok = 0;
    if (!state && !other) return 1;
    tg_ui *ui = popup("fpvos_switch");
    if (!ui) {
        refused(state ? "Analog has the radio" : other);
        return 0;
    }
    if (!state) {
        refused(other);
        note(ui, other, "Close it first, then choose FPVOS again");
        tg_ui_close(ui);
        return 0;
    }
    if (state > 0) {
        tg_ui_message(ui, "", "");
        if (tg_ui_dialog(ui, "Switch to fpvOS?", "Analog is running and has the radio. Its video stops when you switch.", "Switch", "Keep Analog", 0) != 1) {
            refused("Analog has the radio");
            tg_ui_close(ui);
            return 0;
        }
        state = fpvos_analog_state(TG_PATH_ANALOG_DIR);
        if (state > 0 && fpvos_analog_leave(TG_PATH_ANALOG_DIR) != 0) error = "Analog could not be asked to stop";
        else if (state > 0) {
            tg_ui_message(ui, "Switching to fpvOS", "Analog gives the radio back");
            tg_ui_present(ui);
            for (int ms = 0; ms < TG_FPVOS_ANALOG_WAIT_MS && state > 0; ms += 100) {
                const int k = tg_ui_key(ui, 100);
                if (k == TG_UI_BACK || k == TG_UI_EXIT) {
                    refused("Analog has the radio");
                    tg_ui_close(ui);
                    return 0;
                }
                state = fpvos_analog_state(TG_PATH_ANALOG_DIR);
            }
            if (state > 0) error = "Analog did not give the radio back";
        }
        ok = !state;
    }
    if (!ok) refused(error);
    if (!ok) note(ui, error, "Choose a DJI aircraft, wait for O4, then choose FPVOS again");
    tg_ui_close(ui);
    return ok;
}

/* 1: there is nothing to start: a session runs, or a look for the air unit does not end. That one is ended first: it would keep a session out */
static int go_on(tg_ui *ui) { return fpvos_session_held(g_lock) || stop_session(ui) != 0; }

/* An air unit that was just switched on is on the channel it begins with, whatever is picked. With a session there is nothing to look for */
static int look(const char *number) {
    char bin[TGC_PATH_MAX], data[320], channel[24], seq[32];
    snprintf(data, sizeof data, "--data=%s", g_data);
    snprintf(channel, sizeof channel, "--channel=%d", TG_FPVOS_OPEN8030_DEFAULT_CHANNEL);
    snprintf(seq, sizeof seq, "--seq=%lu", strtoul(number, NULL, 10));
    execl(view_program(bin, sizeof bin), "fpvos_view", "look", data, channel, seq, (char *)NULL);
    return no_program(bin);
}

int main(int argc, char **argv) {
    const char *data = getenv("TG_DATA_DIR"), *run = getenv("TG_RUN_DIR");
    snprintf(g_data, sizeof g_data, "%s", data && *data ? data : TG_PATH_DATA "/fpvos");
    if (!run || !*run) run = TG_PATH_RUN "/fpvos";
    snprintf(g_run, sizeof g_run, "%s", run);
    snprintf(g_lock, sizeof g_lock, "%s/" TG_FPVOS_LOCK_FILE, run);
    snprintf(g_leave, sizeof g_leave, "%s/" TG_FPVOS_LEAVE_FILE, run);
    snprintf(g_status, sizeof g_status, "%s/" TG_HOME_STATUS, run);
    snprintf(g_channel, sizeof g_channel, "%s/" TG_FPVOS_CHANNEL_FILE, run);

    int ch = fpvos_ch_load(g_data), what = DO_WATCH;
    if (argc > 1 && !strcmp(argv[1], "--look")) return look(argc > 2 ? argv[2] : "0");
    if (argc > 1 && !strcmp(argv[1], "--last")) {
        if (go_on(NULL)) return 0;
    } else {
        const int pair = argc > 1 && !strcmp(argv[1], "--pair"), watts = argc > 1 && !strcmp(argv[1], "--power"), mode = argc > 1 && !strcmp(argv[1], "--video"),
                  wide = argc > 1 && !strcmp(argv[1], "--width");
        tg_ui *ui = tg_ui_open_popup("fpvos_channels");
        if (!ui) return 1;
        tg_ui_key_sounds(ui);
        if (watts || mode || wide) {
            const int rc = watts ? power(ui) : wide ? width(ui) : video(ui, run);
            tg_ui_close(ui);
            return rc;
        }
        if (pair && !TG_S2DSP_TX_LIVE) refuse_pairing(ui), what = DO_NOTHING;
        else what = pair ? DO_PAIR : list(ui, &ch);
        if (what == DO_PAIR && stop_session(ui) != 0) what = DO_NOTHING;
        tg_ui_close(ui);
        if (what == DO_NOTHING) return 0;
        if (what == DO_WATCH) {
            char path[320], text[32];
            snprintf(path, sizeof path, "%s/" TG_FPVOS_CONF_FILE, g_data);
            fpvos_ch_text(ch, text, sizeof text);
            if (tgc_write_str(path, text) != 0) return 1;
            if (go_on(NULL)) return 0; /* the session takes it up */
        }
    }
    if (!fpvos_home_lets(TG_PATH_RUN, 0)) { /* the list, or "Pair fpvOS" on the console, with nobody who asked */
        tg_ui *ui = popup("fpvos_home");
        if (!ui) return 1;
        note(ui, "fpvOS starts from Home", FPVOS_BY_HOME_WHY);
        tg_ui_close(ui);
        return 0;
    }
    if (!radio_ready()) return 0;
    char bin[TGC_PATH_MAX];
    execl(view_program(bin, sizeof bin), "fpvos_view", "session", what == DO_PAIR ? "--pair" : (char *)NULL, (char *)NULL);
    return no_program(bin);
}
