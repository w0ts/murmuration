/*
 * The rescue menu. tgd starts it in rescue mode (device/runtime/tgd/rescue.c) and does what is chosen;
 * this program only draws and reports, and touches no file or setting itself. It depends on nothing
 * that another part can break: no palette, no settings, no menu file, no sounds.
 *
 *   tinkerglass_rescue --why module --part <module> --reason <text> --instead 0|1
 *   tinkerglass_rescue --why failed|back|asked|owed [--previous|--earlier <version dir>] [--suspect <part>] [--held 1] [--modules 1]
 *
 * It waits for keys with a timeout and never uses tg_ui's own dialogs, as those wait without one:
 * tgd takes silence for a hang.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "tg_ui.h"
#include "rescue.h"

#ifndef TG_BUILD_VERSION
#define TG_BUILD_VERSION "dev"
#endif

#define BG     THEME_RESCUE_BG
#define ROW    THEME_RESCUE_ROW
#define ROW_ON THEME_RESCUE_ROW_ON
#define ACCENT THEME_ACCENT
#define TEXT   THEME_RESCUE_TEXT
#define MUTED  THEME_RESCUE_MUTED
#define AMBER  THEME_WARN

#define PRODUCT "Murmuration"

#define LEFT_X 160
#define ROW_W  (TG_UI_W - 2 * LEFT_X)
#define ROW_H  124
#define ROW_GAP 16
#define ROWS_Y 270
#define HINT_Y 980
#define BAR_Y  840
#define BAR_H  170

#define MODULE_BEATS 12
#define OWED_BEATS 30       /* then the bar goes by itself, and the buttons are DJI's again */

enum page { MAIN, CONFIRM, WORKING, OWED, MODULE };
enum { AGAIN, DJI, ALONE, PREVIOUS };       /* the last two only when there is one */

typedef struct {
    int failed, asked;           /* starts failed; the home screen asked; else Back was held */
    int held;                    /* it may still be down: that hold does nothing, as its press came before our buttons */
    const char *previous, *suspect;
    int proven;                  /* previous was seen working; else it is only the one before an update */
    const char *part, *reason;   /* a module that does not run */
    int instead;                 /* the last ones that worked do */
    enum page page;
    int modules;                 /* some are stored */
    int sel, yes;                /* sel: which of rows() */
    const char *working;
} menu;

static int report(char what) {
    ssize_t n;
    do n = write(RESCUE_FD, &what, 1); while (n < 0 && errno == EINTR);
    return n == 1 ? 0 : -1;
}

/* What the menu shows, from the top. */
static int rows(const menu *m, int *what) {
    int n = 0;
    what[n++] = AGAIN;
    what[n++] = DJI;
    if (m->modules) what[n++] = ALONE;
    if (m->previous) what[n++] = PREVIOUS;
    return n;
}

/* ---- drawing ---------------------------------------------------------------- */

static void row(tg_ui *ui, int i, int on, const char *label, const char *detail) {
    int y = ROWS_Y + i * (ROW_H + ROW_GAP);
    tg_ui_rect(ui, LEFT_X, y, ROW_W, ROW_H, 20, on ? ROW_ON : ROW);
    if (on) tg_ui_outline(ui, LEFT_X - 6, y - 6, ROW_W + 12, ROW_H + 12, 26, 5, ACCENT);
    tg_ui_text(ui, TG_FONT_STRONG, LEFT_X + 36, y + 20, label, TEXT);
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X + 36, y + 72, detail, MUTED);
}

static void lines(tg_ui *ui, int y, const char *const *text, int n) {
    for (int i = 0; i < n; i++) tg_ui_text(ui, TG_FONT_BODY, LEFT_X, y + i * 58, text[i], TEXT);
}

/* "v<version>-<id>", a version's folder: the version alone, as Home's About says it */
static void version_of(const char *dir, char *out, size_t n) {
    const char *from = dir[0] == 'v' ? dir + 1 : dir, *end = strrchr(from, '-');
    snprintf(out, n, "%.*s", end ? (int)(end - from) : (int)strlen(from), from);
}

static void draw_main(tg_ui *ui, const menu *m) {
    char why[200], previous[160], installed[96], before[96];
    if (m->asked) snprintf(why, sizeof why, "Opened from Settings.");
    else if (!m->failed) snprintf(why, sizeof why, "Opened with Back at power-on.");
    else if (m->suspect) snprintf(why, sizeof why, "Start failed repeatedly. Probable cause: \"%s\".", m->suspect);
    else snprintf(why, sizeof why, "Start failed repeatedly.");
    tg_ui_text(ui, TG_FONT_BODY, LEFT_X, 176, why, m->failed ? AMBER : MUTED);
    snprintf(installed, sizeof installed, "Version %s", TG_BUILD_VERSION);
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X, 226, installed, MUTED);
    int at = 2;                  /* as rows() */
    row(ui, 0, m->sel == 0, "Try again", "Normal restart. After another failure: rescue menu");
    row(ui, 1, m->sel == 1, "DJI mode", m->failed ? "DJI system until next power-on. Repair with a computer over USB"
                                                        : "DJI system until next power-on");
    if (m->modules) { row(ui, at, m->sel == at, "Start without modules", "Restart, base system only"); at++; }
    if (m->previous) {
        version_of(m->previous, before, sizeof before);
        snprintf(previous, sizeof previous, "Restore %s and restart", before);
        row(ui, at, m->sel == at, m->proven ? "Last working version" : "Previous version", previous);
    }
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X, HINT_Y, m->held ? "Joystick: choose. Press: OK. Release Back, then hold 2 s: DJI mode."
                                                               : "Joystick: choose. Press: OK. Hold Back: DJI mode.", MUTED);
}

static void draw_confirm(tg_ui *ui, const menu *m) {
    char a[160], before[96];
    version_of(m->previous, before, sizeof before);
    snprintf(a, sizeof a, "Restore %s?", before);
    const char *const text[] = { a, "Replaces the installed version. Settings kept.", "Do not power off until the goggles restart." };
    lines(ui, 300, text, 3);
    static const char *const label[] = { "Cancel", "Restore" };
    for (int i = 0; i < 2; i++) {
        int x = LEFT_X + i * 420, on = m->yes == i;
        tg_ui_rect(ui, x, 560, 380, 100, 20, on ? ROW_ON : ROW);
        if (on) tg_ui_outline(ui, x - 6, 554, 392, 112, 26, 5, ACCENT);
        tg_ui_text(ui, TG_FONT_STRONG, x + (380 - tg_ui_text_width(ui, TG_FONT_STRONG, label[i])) / 2, 586, label[i], TEXT);
    }
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X, HINT_Y, "Left, Right: choose. Press: OK. Back: cancel.", MUTED);
}

/* A bar, not a page: DJI's UI, and an aircraft's picture, stay visible around it. */
static void draw_owed(tg_ui *ui) {
    tg_ui_rect(ui, LEFT_X, BAR_Y, ROW_W, BAR_H, 20, BG);
    tg_ui_text(ui, TG_FONT_STRONG, LEFT_X + 36, BAR_Y + 24, "Power off and on before flying with a DJI drone.", AMBER);
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X + 36, BAR_Y + 80, "Home stopped during a recording. DJI recorder settings not restored.", TEXT);
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X + 36, BAR_Y + 120, "Press any button to close.", MUTED);
}

static void draw_module(tg_ui *ui, const menu *m) {
    char what[120], why[260];
    snprintf(what, sizeof what, "Module not started: %.60s", m->part);
    snprintf(why, sizeof why, "Reason: %.70s", m->reason);
    tg_ui_rect(ui, LEFT_X, BAR_Y, ROW_W, BAR_H, 20, BG);
    tg_ui_text(ui, TG_FONT_STRONG, LEFT_X + 36, BAR_Y + 24, what, AMBER);
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X + 36, BAR_Y + 80, why, TEXT);
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X + 36, BAR_Y + 120, m->instead ? "Last working modules active. Press any button to close."
                                                                          : "Repair with a computer over USB. Press any button to close.", MUTED);
}

static int bar(const menu *m) { return m->page == OWED || m->page == MODULE; }

static int draw(tg_ui *ui, const menu *m) {
    if (m->page == MODULE) { draw_module(ui, m); return tg_ui_present(ui); }
    if (m->page == OWED) { draw_owed(ui); return tg_ui_present(ui); }
    tg_ui_rect(ui, 0, 0, TG_UI_W, TG_UI_H, 0, BG);
    tg_ui_text(ui, TG_FONT_SMALL, LEFT_X, 48, PRODUCT, MUTED);
    tg_ui_text(ui, TG_FONT_TITLE, LEFT_X, 90, "Rescue menu", TEXT);
    if (m->page == MAIN) draw_main(ui, m);
    else if (m->page == CONFIRM) draw_confirm(ui, m);
    else tg_ui_text(ui, TG_FONT_BODY, LEFT_X, 300, m->working, TEXT);
    return tg_ui_present(ui);
}

/* ---- keys ------------------------------------------------------------------- */

static char choose(menu *m, char what, const char *working) {
    m->page = WORKING;
    m->working = working;
    return what;
}

/* The menu after a key; the choice to report, 0 for none. */
static char key(menu *m, int k) {
    if (m->page == WORKING) return 0;
    if (m->page == MODULE) return RESCUE_DJI;
    if (k == TG_UI_EXIT) return choose(m, RESCUE_LEAVE, "Starting DJI mode…");
    if (bar(m)) return RESCUE_DJI;
    if (k == TG_UI_BACK) { m->page = MAIN; return 0; }   /* on the menu itself nothing: it is still being tapped from power-on */
    if (m->page == CONFIRM) {
        if (k == TG_UI_LEFT) m->yes = 0;
        if (k == TG_UI_RIGHT) m->yes = 1;
        if (k != TG_UI_OK) return 0;
        if (m->yes) return choose(m, RESCUE_PREVIOUS, "Restoring previous version. Do not power off.");
        m->page = MAIN;
        return 0;
    }
    if (m->page != MAIN) return 0;
    int what[4], n = rows(m, what);
    if (k == TG_UI_DOWN && m->sel < n - 1) m->sel++;
    if (k == TG_UI_UP && m->sel > 0) m->sel--;
    if (k != TG_UI_OK) return 0;
    switch (what[m->sel]) {
    case AGAIN: return choose(m, RESCUE_AGAIN, "Restarting the goggles…");
    case DJI: return choose(m, RESCUE_DJI, "Starting DJI mode…");
    case ALONE: return choose(m, RESCUE_ALONE, "Restarting the goggles…");
    default: m->page = CONFIRM; m->yes = 0; return 0;
    }
}

int main(int argc, char **argv) {
    menu m = { .part = "", .reason = "" };
    for (int i = 1; i + 1 < argc; i += 2) {
        if (!strcmp(argv[i], "--why")) { m.failed = !strcmp(argv[i + 1], RESCUE_WHY_FAILED); m.asked = !strcmp(argv[i + 1], RESCUE_WHY_ASKED); if (!strcmp(argv[i + 1], RESCUE_WHY_OWED)) m.page = OWED; }
        else if (!strcmp(argv[i], "--previous") || !strcmp(argv[i], "--earlier")) { m.previous = argv[i + 1]; m.proven = argv[i][2] == 'p'; }
        else if (!strcmp(argv[i], "--suspect")) m.suspect = argv[i + 1];
        else if (!strcmp(argv[i], "--held")) m.held = 1;
        else if (!strcmp(argv[i], "--modules")) m.modules = 1;
        else if (!strcmp(argv[i], "--part")) { m.part = argv[i + 1]; m.page = MODULE; }
        else if (!strcmp(argv[i], "--reason")) m.reason = argv[i + 1];
        else if (!strcmp(argv[i], "--instead")) m.instead = argv[i + 1][0] == '1';
    }
    signal(SIGPIPE, SIG_IGN);
    tg_ui *ui = bar(&m) ? tg_ui_open_popup_at("rescue", LEFT_X, BAR_Y, ROW_W, BAR_H) : tg_ui_open("rescue");
    /* the video plane is taken when an aircraft's picture shows: then over it, drawn by core.display */
    if (!ui && !bar(&m)) ui = tg_ui_open_popup_at("rescue", 0, 0, TG_UI_W, TG_UI_H);
    if (!ui) return 1;
    int dirty = 1, shown = 0, rc = 0, beats = 0;
    for (;;) {
        if (dirty) dirty = draw(ui, &m) != 0;
        /* a picture that does not get through is not reported: tgd then ends this */
        if (!dirty && report(shown ? RESCUE_ALIVE : RESCUE_SHOWN) < 0) { rc = 1; break; }
        shown |= !dirty;
        int k = tg_ui_key(ui, RESCUE_BEAT_MS);
        if (k == TG_UI_NONE && (!bar(&m) || ++beats < (m.page == OWED ? OWED_BEATS : MODULE_BEATS))) continue;
        if (k == TG_UI_EXIT && m.page == WORKING) break;
        /* the end of the buttons, or being stopped, looks like Back held, but does not go away */
        if (k == TG_UI_EXIT && tg_ui_key(ui, 0) == TG_UI_EXIT) { rc = 1; break; }
        if (k != TG_UI_BACK && k != TG_UI_EXIT) report(RESCUE_PRESSED);
        char what = key(&m, k);
        if (what && report(what) < 0) { rc = 1; break; }
        if (what && m.page == MODULE) break;     /* tgd does not end this one */
        dirty = 1;
    }
    tg_ui_close(ui);
    return rc;
}
