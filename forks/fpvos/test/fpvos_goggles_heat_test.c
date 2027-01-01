/*
 * fpvos_goggles_heat_test.c — What the pilot reads when the goggles' transmitter gets hot, and the second stop.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "fpvos_goggles_heat.h"

static fpvos_goggles_heat h;
static char text[64];

/* As the radio core puts it together (txdfe.c, ap_fpvos.c), with its own judgement of the temperatures */
static int look(int pa0, int pa1, int die_d10) {
    static uint8_t hot;
    struct fpvos_tx_temps t;
    fpvos_tx_temps_eval((int16_t)pa0, (int16_t)pa1, (int16_t)die_d10, &t);
    hot = fpvos_tx_temps_hold(&t, hot);
    const uint32_t flags = t.valid | (uint32_t)t.throttle << 1 | (uint32_t)t.cutoff << 2;
    const int say = fpvos_goggles_heat_step(&h, (uint32_t)(uint8_t)pa0 | (uint32_t)(uint8_t)pa1 << 8 | (uint32_t)(uint16_t)die_d10 << 16, flags);
    text[0] = 0;
    (void)fpvos_air_text(say, h.value, text, sizeof text);
    return say;
}

static void words(void) {
    assert(fpvos_goggles_heat_step(&h, 0u, 0u) == FPVOS_AIR_SAY_NONE && h.is == FPVOS_GH_OK); /* nothing told yet */
    assert(look(50, 48, 520) == FPVOS_AIR_SAY_NONE && look(74, 70, 840) == FPVOS_AIR_SAY_NONE);
    assert(look(75, 70, 800) == FPVOS_AIR_SAY_OWN_WARM && !strcmp(text, "Goggles hot (75 C): video may stop"));
    assert(look(74, 70, 800) == FPVOS_AIR_SAY_NONE && look(76, 70, 800) == FPVOS_AIR_SAY_NONE); /* once */
    assert(look(80, 70, 800) == FPVOS_AIR_SAY_OWN_LOW && !strcmp(text, "Goggles hot (80 C): low power"));
    assert(!fpvos_goggles_heat_stopped(&h));
    assert(look(85, 70, 800) == FPVOS_AIR_SAY_OWN_STOP && !strcmp(text, "Goggles too hot (85 C): video stops"));
    assert(look(82, 70, 800) == FPVOS_AIR_SAY_NONE && fpvos_goggles_heat_stopped(&h)); /* still off, still in the strip */
    assert(fpvos_goggles_heat_text(&h, text, sizeof text) && strstr(text, "video stops"));
    assert(look(78, 70, 800) == FPVOS_AIR_SAY_NONE && !fpvos_goggles_heat_stopped(&h));
    /* it sends again, with low power until it is 5 C below; the strip says that as long, and no box comes again and again */
    assert(fpvos_goggles_heat_text(&h, text, sizeof text) && !strcmp(text, "Goggles hot (78 C): low power"));
    assert(look(80, 70, 800) == FPVOS_AIR_SAY_NONE && look(75, 70, 800) == FPVOS_AIR_SAY_NONE && h.is == FPVOS_GH_LOW);
    assert(look(74, 70, 800) == FPVOS_AIR_SAY_NONE && h.is == FPVOS_GH_WARM);
    assert(look(60, 60, 600) == FPVOS_AIR_SAY_NONE && !fpvos_goggles_heat_text(&h, text, sizeof text));
    assert(look(60, 60, 860) == FPVOS_AIR_SAY_OWN_WARM && h.value == 86); /* the chip's limits are 10 higher */
    assert(look(60, 60, 955) == FPVOS_AIR_SAY_OWN_STOP && h.value == 95);
    assert(look(60, 60, 600) == FPVOS_AIR_SAY_NONE);
    /* a sensor that is gone, also from cool */
    assert(look(0, 0, 0) == FPVOS_AIR_SAY_OWN_BLIND && fpvos_goggles_heat_stopped(&h) && !strcmp(text, "Goggles: no temperature, video stops"));
    assert(look(60, 60, 600) == FPVOS_AIR_SAY_NONE && !fpvos_goggles_heat_stopped(&h));
    assert(look(-99, 60, 600) == FPVOS_AIR_SAY_OWN_BLIND);
    /* the strip cuts at 40 letters */
    for (int say = FPVOS_AIR_SAY_OWN_WARM; say <= FPVOS_AIR_SAY_OWN_BLIND; say++) assert(fpvos_air_text(say, 100, text, sizeof text) && strlen(text) <= 40u);
}

static char dir[] = "/tmp/fpvos_soc_XXXXXX";
static void put(const char *name, const char *v) {
    char p[200];
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (!v) { (void)unlink(p); return; }
    FILE *f = fopen(p, "w");
    assert(f && fputs(v, f) >= 0 && fclose(f) == 0);
}

static void second(void) {
    assert(mkdtemp(dir));
    assert(fpvos_soc_hottest(dir) == FPVOS_SOC_NONE && !fpvos_soc_stops(FPVOS_SOC_NONE, 0)); /* not there */
    put("temp0", "54000\n"); put("temp1", "52000\n"); put("temp2", "96100\n"); put("temp3", "junk\n");
    put("start", "0\n");
    assert(fpvos_soc_hottest(dir) == FPVOS_SOC_NONE); /* stopped: these are old */
    put("start", "1\n");
    assert(fpvos_soc_hottest(dir) == 96100 && fpvos_soc_stops(96100, 1) && fpvos_soc_stops(96100, 0));
    assert(!fpvos_soc_stops(94999, 1) && fpvos_soc_stops(94999, 0) && !fpvos_soc_stops(89999, 0));
    put("temp2", "999000\n"); put("temp0", "-274000\n");
    assert(fpvos_soc_hottest(dir) == 52000);
    put("temp1", "0\n");
    assert(fpvos_soc_hottest(dir) == FPVOS_SOC_NONE); /* no number that can be */
    put("temp1", "52000\n");
    put("temp2", "-5000\n"); put("temp0", NULL);
    assert(fpvos_soc_hottest(dir) == 52000);
    put("temp1", NULL); put("temp2", NULL); put("temp3", NULL); put("start", NULL);
    assert(rmdir(dir) == 0);
}

static int soc(fpvos_soc_watch *w, long mc) {
    int say;
    const int end = fpvos_soc_step(w, mc, &say);
    return end * 100 + say;
}
static void second_told(void) {
    fpvos_soc_watch w = { 0 };
    assert(soc(&w, FPVOS_SOC_NONE) == 0 && !w.warm && soc(&w, 89999) == 0);
    assert(soc(&w, 90000) == FPVOS_AIR_SAY_OWN_WARM && w.value == 90 && soc(&w, 91000) == 0);
    assert(soc(&w, 96000) == 0 && soc(&w, 94000) == 0);                 /* one odd reading */
    assert(soc(&w, 95000) == 0 && soc(&w, 95000) == 100 + FPVOS_AIR_SAY_OWN_STOP && w.value == 95);
    w = (fpvos_soc_watch){ 0 };
    assert(soc(&w, 99000) == FPVOS_AIR_SAY_OWN_WARM && soc(&w, 99000) == 100 + FPVOS_AIR_SAY_OWN_STOP); /* told before the end, however fast */
    w = (fpvos_soc_watch){ 0 };
    assert(soc(&w, 90000) && soc(&w, 86000) == 0 && w.warm && soc(&w, 84999) == 0 && !w.warm && soc(&w, 90000) == FPVOS_AIR_SAY_OWN_WARM);
    /* a receiver after a hot one: not between the throttle and the cut-off */
    assert(!fpvos_goggles_still_hot(0, 3u) && fpvos_goggles_still_hot(1, 3u) && fpvos_goggles_still_hot(1, 5u) && !fpvos_goggles_still_hot(1, 9u));
}

int main(void) {
    words();
    second();
    second_told();
    printf("fpvos_goggles_heat_test: OK\n");
    return 0;
}
