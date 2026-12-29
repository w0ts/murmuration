/*
 * fpvos_video_test.c — the video modes: what is asked for, what comes, and which an air unit has.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_video.h"

static int row(const char *s) { return fpvos_video_parse(s, strlen(s)); }

int main(void) {
    assert(FPVOS_VIDEOS <= 32 && !strcmp(k_fpvos_video[FPVOS_VIDEO_DEFAULT].label, "1080p 60"));
    for (int i = 0; i < FPVOS_VIDEOS; i++) {
        char t[32];
        const ar8030_picture_mode a = k_fpvos_video[i].ask, comes = { a.width, a.height, k_fpvos_video[i].fps };
        snprintf(t, sizeof t, "%ux%u@%u", a.width, a.height, a.fps);
        assert(row(t) == i && fpvos_video_row(&a) == i && fpvos_video_fps(&a) == k_fpvos_video[i].fps);
        const ar8030_picture_mode again = fpvos_video_ask(comes), same = fpvos_video_ask(a);
        assert(!memcmp(&again, &a, sizeof a) && !memcmp(&same, &a, sizeof a));
    }
    static const char *const none[] = { "", "1280x720", "1280x720@61", "1280x720@60x", "x", "1280x720@60 ", "12800000000000000000x720@60" };
    for (size_t i = 0; i < sizeof none / sizeof none[0]; i++) assert(row(none[i]) == -1);
    const ar8030_picture_mode odd = { 640u, 480u, 30u }, same = fpvos_video_ask(odd);
    assert(fpvos_video_fps(&odd) == 30u && !memcmp(&same, &odd, sizeof odd));

    /* as in the info of a P1 Air, and with its share of the sensor behind the rate */
    static const char list[] = "1920x1080@60,1280x720@60,7x7@7,1280x720@90:67,1280x720@120\nrun=1";
    const char *end = strchr(list, '\n');
    assert(fpvos_video_list(list, end) == (1u << row("1920x1080@60") | 1u << row("1280x720@60") | 1u << row("1280x720@90") | 1u << row("1280x720@120")));
    assert(!fpvos_video_list(list, list));
    assert(fpvos_video_need(FPVOS_VIDEO_50) == (1u << row("1280x720@50") | 1u << row("1920x1080@50")));
    printf("fpvos_video_test: OK\n");
    return 0;
}
