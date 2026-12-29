/* What is chosen, and how the link gets there.
 *   cc -std=c11 -Wall -Wextra -Werror -Iinclude -Igen test/fpvos_channels_test.c -o /tmp/fpvos_channels_test
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#define _GNU_SOURCE /* mkdtemp() */
#include <assert.h>
#include <stdlib.h>
#include <unistd.h>

#include "fpvos_channels.h"

static int saved(const char *dir, const char *text) {
    char p[320];
    snprintf(p, sizeof p, "%s/" TG_FPVOS_CONF_FILE, dir);
    if (!text) return unlink(p), fpvos_ch_load(dir);
    FILE *f = fopen(p, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
    return fpvos_ch_load(dir);
}

int main(void) {
    char dir[] = "/tmp/fpvos_ch_XXXXXX", t[32];
    assert(mkdtemp(dir));
    assert(saved(dir, "channel=24\n") == 24 && saved(dir, "channel=3\n") == 15 && fpvos_ch_fixed(dir) == 15);
    assert(saved(dir, "channel=auto\n") == FPVOS_CH_AUTO && fpvos_ch_fixed(dir) == 15); /* another version's: without "VTX control" it stays on one */
    assert(saved(dir, "channel=hop\n") == FPVOS_CH_HOP && fpvos_ch_fixed(dir) == 15);
    assert(saved(dir, "channel=24\n") == 24 && fpvos_ch_fixed(dir) == 24);
    static const int all[6] = { FPVOS_CH_AUTO, FPVOS_CH_HOP, 23, 24, 25, 15 };
    for (int i = 0; i < 6; i++) {
        fpvos_ch_text(all[i], t, sizeof t);
        assert(saved(dir, t) == all[i]);
    }
    assert(saved(dir, NULL) == 15 && rmdir(dir) == 0);
    for (int i = 1; i < FPVOS_NCH; i++) assert(FPVOS_CH[i].mhz > FPVOS_CH[i - 1].mhz); /* the list shows them by frequency */

    fpvos_ch_levels l = { 0 };
    assert(fpvos_ch_quietest(&l, 15) == 15);
    l = (fpvos_ch_levels){ 1, { -70, -80, -75, -50 }, { -72, -82, -80, -73 } };
    assert(fpvos_ch_quietest(&l, 15) == 24);  /* 7 dB */
    l.low[3] = -75;
    assert(fpvos_ch_quietest(&l, 15) == 15);  /* 5 dB: loud on average only as the air unit is there */
    assert(fpvos_ch_quietest(&l, 24) == 24);

    /* One channel: told with each link, also when it is there, so that it stays */
    fpvos_place p = { 0 };
    assert(fpvos_place_step(&p, 24, 1, 15, &l, 0) == FPVOS_PLACE_LIST && p.n == 1 && p.khz[0] == 5770000);
    assert(fpvos_place_step(&p, 24, 1, 15, &l, 0) == FPVOS_PLACE_GO && p.to == 24);
    assert(fpvos_place_step(&p, 24, 1, 15, &l, 0) == FPVOS_PLACE_NOTHING);
    assert(fpvos_place_step(&p, 24, 1, 24, &l, 0) == FPVOS_PLACE_THERE);
    for (int i = 0; i < 9; i++) assert(fpvos_place_step(&p, 24, 1, 24, &l, 0) == FPVOS_PLACE_NOTHING);
    assert(fpvos_place_step(&p, 24, 2, 15, &l, 0) == FPVOS_PLACE_LIST); /* it restarted */
    assert(fpvos_place_step(&p, 25, 2, 15, &l, 0) == FPVOS_PLACE_LIST && p.khz[0] == 5805000); /* chosen in between */
    assert(fpvos_place_step(&p, 25, 2, 15, &l, 0) == FPVOS_PLACE_GO && p.to == 25);

    /* It does not go: three times */
    int lists = 0, end = 0;
    p = (fpvos_place){ 0 };
    for (int i = 0; i < 60; i++) {
        const int s = fpvos_place_step(&p, 24, 1, 15, &l, 0);
        lists += s == FPVOS_PLACE_LIST;
        end += s == FPVOS_PLACE_NOT;
    }
    assert(lists == 3 && end == 1);
    /* It loses us with each move and comes back: three times too, until another one is chosen */
    lists = end = 0;
    p = (fpvos_place){ 0 };
    for (uint32_t k = 1; k < 10; k++) {
        for (int i = 0; i < 3; i++) {
            const int s = fpvos_place_step(&p, 24, k, 15, &l, 0);
            lists += s == FPVOS_PLACE_LIST;
            end += s == FPVOS_PLACE_NOT;
        }
    }
    assert(lists == 3 && end >= 1);
    assert(fpvos_place_step(&p, 23, 10, 15, &l, 0) == FPVOS_PLACE_LIST);

    /* AUTO: to the quietest one, or it stops where it is. AUTO HOP: it chooses */
    p = (fpvos_place){ 0 };
    assert(fpvos_place_step(&p, FPVOS_CH_HOP, 1, 15, &l, 0) == FPVOS_PLACE_LIST && p.n == 4);
    assert(fpvos_place_step(&p, FPVOS_CH_HOP, 1, 23, &l, 0) == FPVOS_PLACE_GO && p.to == 23);
    assert(fpvos_place_step(&p, FPVOS_CH_HOP, 1, 25, &l, 0) == FPVOS_PLACE_THERE);
    assert(fpvos_place_step(&p, FPVOS_CH_HOP, 1, 24, &l, 0) == FPVOS_PLACE_NOTHING);
    assert(fpvos_place_step(&p, FPVOS_CH_AUTO, 1, 15, &l, 0) == FPVOS_PLACE_LIST && p.to == 15 && p.n == 4);
    /* 5839 MHz is loud, on the bench of 2026-12-28 from our own air unit. Once the link tells: is it clean there? */
    static const struct { int from, clean, to; } k_auto[] = { { 4, 38, 15 }, { 4, FPVOS_CH_CLEAN, 15 }, { 4, 12, 23 }, { 99, 0, 23 } };
    l = (fpvos_ch_levels){ 1, { 62.5f, 63.5f, 62.7f, 105.1f }, { 61.9f, 62.8f, 61.9f, 98.7f } };
    for (int k = 0; k < 4; k++) {
        int s = FPVOS_PLACE_NOTHING, i = 0;
        p = (fpvos_place){ 0 };
        for (; i < 30 && s == FPVOS_PLACE_NOTHING; i++) s = fpvos_place_step(&p, FPVOS_CH_AUTO, 1, 15, &l, i >= k_auto[k].from ? k_auto[k].clean : 0);
        assert(s == FPVOS_PLACE_LIST && p.to == k_auto[k].to && i == (k_auto[k].from < FPVOS_CH_LOOK_S ? k_auto[k].from : FPVOS_CH_LOOK_S) + 1);
    }
    printf("fpvos_channels_test: ok\n");
    return 0;
}
