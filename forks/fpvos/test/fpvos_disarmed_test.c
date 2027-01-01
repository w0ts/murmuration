/* fpvos_disarmed_test.c: known to be disarmed, or not (include/fpvos_disarmed.h). SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>
#include <stdio.h>

#include "fpvos_disarmed.h"

#define S 1000000u

static fpvos_armed_seen G;
static uint64_t g_now = 100u * S;
static ar8030_air_report R = { .low_power = 1, .low_setting = 1, .temp_c = 50 };

/* `s` seconds with four reports each; the last look's answer */
static int after(int s, int fc) {
    int is = -1;
    for (int i = 0; i < 4 * s; i++) R.count++, g_now += S / 4u, is = fpvos_disarmed(&G, fc, 1u, &R, g_now);
    return is;
}

int main(void) {
    assert(!fpvos_disarmed(&G, 0, 1u, &R, g_now)); /* a new link: the word may be of the last one */
    assert(!after(2, 0) && after(1, 0) == 1);

    /* only by the flight controller's word: none is none, whatever the air unit's power, setting and temperature are */
    for (int low = -1; low < 2; low++)
        for (int set = -1; set < 2; set++)
            for (int hot = 0; hot < 3; hot++) {
                R.low_power = (int8_t)low, R.low_setting = (int8_t)set, R.temp_c = hot == 2 ? AR8030_NO_TEMP : hot ? 90 : 50;
                assert(!after(5, -1) && !after(1, 1));
                assert(after(2, 0) == !(low == 0 && set == 1)); /* full power, which it has only while armed: the two contradict each other */
            }
    R.low_power = 0, R.low_setting = 1, R.temp_c = 50;
    assert(!after(2, 0));
    g_now += 4u * S; /* no report for three seconds: its power says nothing any more, and the word counts */
    assert(fpvos_disarmed(&G, 0, 1u, &R, g_now) == 1);

    R.low_power = 1;
    assert(after(1, 0) == 1);
    R.count++;
    assert(!fpvos_disarmed(&G, 0, 2u, &R, g_now)); /* another link */
    printf("fpvos_disarmed_test: ok\n");
    return 0;
}
