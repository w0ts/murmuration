// SPDX-License-Identifier: AGPL-3.0-or-later
/* tg_ui_present_lines: what an app says that it has drawn on gets into the frame file, together with whatever else was drawn, and
 * nothing else is looked at. argv: seed. Prints "ok", or what is wrong. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "ui_internal.h"

enum { ALL = TG_UI_W * TG_UI_H };
static unsigned rnd(unsigned n) { return (unsigned)rand() % n; }
static int differs(const tg_ui *ui) { return memcmp(ui->px, tg_popup_pixels(ui->popup_map), (size_t)ALL * 4) != 0; }
static int wrong(const char *what, int round) { printf("round %d: %s\n", round, what); return 1; }

int main(int argc, char **argv) {
    srand(argc > 1 ? (unsigned)atoi(argv[1]) : 1);
    tg_ui *ui = tg_ui_open_popup_at("lines-test", 0, 0, TG_UI_W, TG_UI_H);
    if (!ui || !ui->popup) return wrong("open failed", 0);
    static uint64_t lines[TG_UI_LINES];
    tg_ui_rect(ui, 0, 0, TG_UI_W, TG_UI_H, 0, 0xff102030u);
    tg_ui_present_lines(ui, lines);
    if (differs(ui)) return wrong("the first frame is whole", 0);
    for (int i = 1; i <= 60; i++) {
        memset(lines, 0, sizeof lines);
        uint32_t *px = tg_ui_pixels_in(ui, 0, 0, 0, 0);
        for (unsigned k = rnd(2000); k > 0; k--) {
            const unsigned at = k == 1 ? ALL - 1 : k == 2 ? 0 : rnd(ALL);
            px[at] = (rnd(9) ? 0xff000000u : 0x80000000u) | rnd(1 << 24) >> (rnd(9) ? 0 : 8);
            if (px[at] >> 24 != 255) px[at] = 0;                    /* as it is in the file, too */
            lines[at / 16 / 64] |= 1ull << (at / 16 % 64);
        }
        const int more = i % 3 == 0;
        if (more) tg_ui_rect(ui, (int)rnd(1700), (int)rnd(1000), 90, 40, 0, 0xff000000u | rnd(1 << 24));
        tg_ui_present_lines(ui, lines);
        if (differs(ui)) return wrong(more ? "lines and a rectangle" : "lines", i);
    }
    /* one that is not told of is not looked at: that is what it is for */
    memset(lines, 0, sizeof lines);
    lines[0] = 1;
    uint32_t *px = tg_ui_pixels_in(ui, 0, 0, 0, 0), was = px[40];
    px[3] ^= 0xffu; px[40] = 0xff000000u | (was ^ 0xffu);
    tg_ui_present_lines(ui, lines);
    if (tg_popup_pixels(ui->popup_map)[3] != px[3] || tg_popup_pixels(ui->popup_map)[40] != was) return wrong("more than the line", 61);
    /* after tg_ui_pixels all of it is */
    (void)tg_ui_pixels(ui);
    tg_ui_present_lines(ui, lines);
    if (differs(ui)) return wrong("a frame that was drawn whole", 62);
    puts("ok");
    tg_ui_close(ui);
    return 0;
}
