/*
 * fpvos_ui_settings_test.c — the menu of the fpvOS UI on top of the settings page.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "fpvos_ui_settings.h"

#define CHECK(x)                                                        \
    do {                                                                \
        if (!(x)) {                                                     \
            fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #x);     \
            exit(1);                                                    \
        }                                                               \
    } while (0)

static int has(const fpvos_ui_pairs *p, const char *want) {
    for (int i = 0; i < p->n; i++)
        if (!strcmp(p->s[i], want)) return 1;
    return 0;
}

static fpvos_ui_menu_act cmd(uint8_t c, uint8_t len, int32_t v) {
    fpvos_ui_menu_act a = { .type = FPVOS_ACT_SEND, .cmd = c, .len = len };
    for (unsigned i = 0; i < len && i < 4u; i++) a.data[i] = (uint8_t)((uint32_t)v >> (8u * i));
    return a;
}

static void wanted(void) {
    CHECK(fpvos_ui_wanted("fpvOS\n", 0) == 1);
    CHECK(fpvos_ui_wanted("Reception HUD\n", 1) == 0);
    CHECK(fpvos_ui_wanted("Automatic", 1) == 1);
    CHECK(fpvos_ui_wanted("Automatic", 0) == 0);
    CHECK(fpvos_ui_wanted("", 1) == 1);
    CHECK(fpvos_ui_wanted("", 0) == 0);
}

/* every value of every setting: the command their code sends for it becomes that setting's label on the page again */
static void every_choice(void) {
    for (int i = 0; i < FPVOS_SETS; i++) {
        for (const fpvos_choice *c = k_fpvos_set[i].choices; c->label; c++) {
            if (c->value == FPVOS_WB_KELVIN) continue;
            uint8_t data[4];
            fpvos_ui_menu_act a = { .type = FPVOS_ACT_SEND, .cmd = k_fpvos_set[i].cmd };
            a.len = (uint8_t)fpvos_set_data(i, c->value, data);
            memcpy(a.data, data, sizeof data);
            fpvos_ui_write w;
            CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_PAGE);
            char line[64];
            snprintf(line, sizeof line, "%s=%s", k_fpvos_set[i].key, c->label);
            CHECK(w.page.n == 1 && has(&w.page, line));
        }
    }
}

static void others(void) {
    fpvos_ui_write w;
    fpvos_ui_menu_act a = cmd(k_fpvos_set[FPVOS_SET_WB].cmd, 4, 5600);
    CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_PAGE);
    CHECK(has(&w.page, TG_FPVOS_WB_KEY "=Temperature") && has(&w.page, TG_FPVOS_WB_KELVIN_KEY "=5600"));
    a = cmd(FPVOS_UI_CMD_STANDBY, 1, 1);
    CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_PAGE && has(&w.page, TG_FPVOS_LOW_POWER_KEY "=1"));
    a = cmd(AR8030_CMD_STRIPS, 1, 1);
    CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_PAGE && has(&w.page, TG_FPVOS_STRIPS_KEY "=Off"));
    a = cmd(AR8030_CMD_STRIPS, 1, 3);
    CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_PAGE && has(&w.page, TG_FPVOS_STRIPS_KEY "=3"));
    a = cmd(FPVOS_UI_CMD_POWER, 4, 101);
    CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_POWER && w.mw == 101);
    a = (fpvos_ui_menu_act){ .type = FPVOS_ACT_SEND, .cmd = FPVOS_UI_CMD_MODE, .len = 6, .data = { 0, 0x80, 0x07, 0x38, 0x04, 60 } };
    CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_VIDEO && !strcmp(w.file, "1920x1080@60\n"));
    a = cmd(0x7fu, 1, 1);
    CHECK(fpvos_ui_send(&a, &w) == FPVOS_UI_TO_NOTHING);
}

/* the rows without a command */
static void rows(void) {
    fpvos_ui_page p = { .width = 20, .max_mcs = -1, .profile = FPVOS_PROFILE_BALANCED, .sync = 1, .strips = 1, .power = 0, .low_power = 1 };
    int32_t before[FPVOS_ROW_COUNT] = { 0 }, now[FPVOS_ROW_COUNT];
    fpvos_ui_page_want(&p, before);
    CHECK(before[FPVOS_ROW_WIDTH] == 20 && before[FPVOS_ROW_MAX_MCS] == 0 && before[FPVOS_ROW_STANDBY] == 1);
    memcpy(now, before, sizeof now);
    fpvos_ui_pairs out;
    fpvos_ui_rows_page(before, now, &out);
    CHECK(out.n == 0);
    now[FPVOS_ROW_WIDTH] = 40;
    now[FPVOS_ROW_MAX_MCS] = -1;
    now[FPVOS_ROW_PROFILE] = FPVOS_PROFILE_LOW;
    now[FPVOS_ROW_SYNC] = 0;
    fpvos_ui_rows_page(before, now, &out);
    CHECK(out.n == 3); /* the bandwidth is the session's, not the page's */
    CHECK(!has(&out, TG_FPVOS_WIDTH_KEY "=40 MHz") && has(&out, TG_FPVOS_MAX_MCS_KEY "=MCS 0"));
    CHECK(has(&out, TG_FPVOS_PROFILE_KEY "=Low latency") && has(&out, TG_FPVOS_SYNC_KEY "=0"));
    /* LEAD TIGHT is the menu's own: the page only says on and off, and only LEAD TIGHT is kept here */
    int32_t want[FPVOS_ROW_COUNT] = { [FPVOS_ROW_SYNC] = 2 };
    fpvos_ui_page_want(&p, want);
    CHECK(want[FPVOS_ROW_SYNC] == 2);
    fpvos_ui_page_not_kept(want);
    CHECK(want[FPVOS_ROW_SYNC] == 2);
    want[FPVOS_ROW_SYNC] = 1;
    fpvos_ui_page_not_kept(want);
    CHECK(want[FPVOS_ROW_SYNC] == FPVOS_UI_MENU_UNSET);
    want[FPVOS_ROW_SYNC] = 2;
    p.sync = 0;
    fpvos_ui_page_want(&p, want);
    CHECK(want[FPVOS_ROW_SYNC] == 0);
    p.sync = 1;
    p.max_mcs = 0; /* their MCS 0 is the menu's -1 */
    fpvos_ui_page_want(&p, before);
    CHECK(before[FPVOS_ROW_MAX_MCS] == -1);
}

/* what the page has is not kept in hud.conf as well */
static void not_kept(void) {
    static fpvos_ui_menu m;
    fpvos_ui_menu_init(&m);
    m.want[FPVOS_ROW_WIDTH] = 40;
    m.want[FPVOS_ROW_PWR] = 101;
    m.want[FPVOS_ROW_THEME] = 1;
    fpvos_ui_page_not_kept(m.want);
    char text[2048];
    CHECK(fpvos_ui_menu_save(&m, text, sizeof text) > 0);
    static fpvos_ui_menu n;
    fpvos_ui_menu_init(&n);
    const int32_t width = n.want[FPVOS_ROW_WIDTH], power = n.want[FPVOS_ROW_PWR];
    fpvos_ui_menu_load(&n, text);
    CHECK(n.want[FPVOS_ROW_WIDTH] == width && n.want[FPVOS_ROW_PWR] == power && n.want[FPVOS_ROW_THEME] == 1);
}

/* an air unit that reports no settings shows the page's */
static void unreported(void) {
    fpvos_ui_page p = { 0 };
    p.air[FPVOS_SET_ROTATE] = 1;
    p.air[FPVOS_SET_SATURATION] = 7;
    static fpvos_ui_air a;
    a.have_info = 1;
    fpvos_ui_page_air(&p, &a);
    CHECK(a.have_settings == 1 && a.angle == 2 && a.saturation == 7);
    a.saturation = 3; /* its own report wins */
    fpvos_ui_page_air(&p, &a);
    CHECK(a.saturation == 3);
}

int main(void) {
    wanted();
    every_choice();
    others();
    rows();
    not_kept();
    unreported();
    puts("fpvos_ui_settings_test: all ok");
    return 0;
}
