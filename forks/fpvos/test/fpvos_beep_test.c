/*
 * fpvos_beep_test.c — the tones: beep.c over a pretended BuzzerManager, and when the aircraft's battery gives one.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <stdint.h>
#include <string.h>
#include "fpvos_sym.h"
static void *fake_sym(const char *name);
#define tg_sym fake_sym
#include "../preload/beep.c"
#undef tg_sym
#undef NDEBUG
#include <assert.h>
#include <stdlib.h>
#include <time.h>

static int g_there = 1, g_buzzer, g_notes, g_ms, g_logged;     /* atomic */
static void *b_get(void) { return &g_buzzer; }
static int b_play(void *b, int hz, int duty, int ms) {
    assert(b == &g_buzzer && hz == 2730 && duty == 7);
    usleep(20000);
    __atomic_add_fetch(&g_ms, ms, __ATOMIC_RELAXED);
    __atomic_add_fetch(&g_notes, 1, __ATOMIC_RELEASE);
    return 0;
}
static void *fake_sym(const char *name) {
    void *p = NULL;
    void *(*get)(void) = b_get;
    int (*play)(void *, int, int, int) = b_play;
    if (g_there && !strcmp(name, "_ZN13BuzzerManager11getInstanceEv")) memcpy(&p, &get, sizeof p);
    if (g_there && !strcmp(name, "_ZN13BuzzerManager8playBackEiii")) memcpy(&p, &play, sizeof p);
    return p;
}
static void quiet(char level, const char *who, const char *fmt, ...) { (void)level; (void)who; if (strstr(fmt, "no tones")) __atomic_store_n(&g_logged, 1, __ATOMIC_RELEASE); }

static void setting(const char *text) {
    FILE *f = fopen(g_settings, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}
static int notes(int want) { /* so many come within 3 s, and no more */
    for (int i = 0; i < 300 && __atomic_load_n(&g_notes, __ATOMIC_ACQUIRE) < want; i++) usleep(10000);
    usleep(300000);
    return __atomic_exchange_n(&g_notes, 0, __ATOMIC_ACQ_REL) == want;
}

static void put(ar8030_osd_screen *s, int r, int c, const char *text) { memcpy(&s->cell[r][c], text, strlen(text)); }

static void test_battery(void) {
    static ar8030_osd_screen s;
    assert(fpvos_osd_batt(&s) == 0);
    put(&s, 10, 20, "LOW BATTERY");
    assert(fpvos_osd_batt(&s) == 1);
    put(&s, 3, 20, " LAND NOW");
    assert(fpvos_osd_batt(&s) == 2);
    memset(&s, 0, sizeof s);
    put(&s, 19, AR8030_OSD_COLS - 7, "LOW BAT");           /* cut off at the edge, going on in the next row or not at all */
    assert(fpvos_osd_batt(&s) == 0);
    s.cell[18][5] = 0x06;
    s.attr[18][5] = 0x03;                                  /* red, but it does not blink */
    assert(fpvos_osd_batt(&s) == 0);
    s.attr[18][5] = 0x41;
    assert(fpvos_osd_batt(&s) == 1);
    s.attr[18][5] = 0x43;
    assert(fpvos_osd_batt(&s) == 2);
    s.cell[18][5] = 0x07;                                  /* another sign blinks */
    assert(fpvos_osd_batt(&s) == 0);

    /* one that blinks counts once; again when it gets worse, or once it has been gone */
    fpvos_batt_tone b = { 0, 0 };
    uint64_t t = 20000000u;
    assert(fpvos_batt_step(&b, 0, t) == FPVOS_TONE_NONE && fpvos_batt_step(&b, 1, t) == FPVOS_TONE_LOW_BATT);
    for (int i = 0; i < 100; i++) assert(fpvos_batt_step(&b, i & 1, t += 250000u) == FPVOS_TONE_NONE);
    assert(fpvos_batt_step(&b, 2, t) == FPVOS_TONE_CRIT_BATT);
    assert(fpvos_batt_step(&b, 1, t + 1000000u) == FPVOS_TONE_NONE && fpvos_batt_step(&b, 0, t + 9999999u) == FPVOS_TONE_NONE);
    assert(fpvos_batt_step(&b, 2, t + 9999999u) == FPVOS_TONE_NONE);
    t += 9999999u;
    assert(fpvos_batt_step(&b, 0, t + FPVOS_BATT_REARM_US) == FPVOS_TONE_NONE);
    assert(fpvos_batt_step(&b, 1, t + FPVOS_BATT_REARM_US + 1u) == FPVOS_TONE_LOW_BATT);
}

int main(void) {
    static const tg_host host = { .log = quiet, .mod_id = "fpvos" };
    char path[] = "/tmp/fpvos_beep_XXXXXX";
    const int fd = mkstemp(path);
    assert(fd >= 0 && close(fd) == 0);
    g_settings = path;
    test_battery();
    for (int t = FPVOS_TONE_NONE; t <= FPVOS_TONES; t++) {  /* all end, and those that are one have a note */
        int n = 0;
        while (fpvos_tone_notes(t)[n].ms) assert(++n < 12);
        assert((n > 0) == (t > FPVOS_TONE_NONE && t < FPVOS_TONES));
    }

    beep_play(FPVOS_TONE_REC_START);                        /* not started: nothing, and nothing later */
    beep_start(&host);
    assert(notes(0));
    beep_play(FPVOS_TONE_REC_START);
    assert(notes(1) && g_ms == 150);
    beep_play(FPVOS_TONE_REC_STOP);
    assert(notes(2));
    beep_play(FPVOS_TONE_NONE);
    beep_play(FPVOS_TONES);                                 /* of a newer service */
    beep_play(-1);
    assert(notes(0));

    /* while one sounds the newest waits */
    beep_play(FPVOS_TONE_REC_FAIL);
    usleep(100000);
    struct timespec a, z;
    clock_gettime(CLOCK_MONOTONIC, &a);
    for (int i = 0; i < 100; i++) beep_play(FPVOS_TONE_REC_STOP);
    beep_play(FPVOS_TONE_REC_START);
    clock_gettime(CLOCK_MONOTONIC, &z);
    assert((z.tv_sec - a.tv_sec) * 1000 + (z.tv_nsec - a.tv_nsec) / 1000000 < 50); /* a caller does not wait for the buzzer */
    assert(notes(4));

    /* the setting, read for each */
    setting("low_power=1\ntones=0\n");
    beep_play(FPVOS_TONE_REC_STOP);
    assert(notes(0));
    setting("tones_x=0\ntones=1\n");
    beep_play(FPVOS_TONE_REC_STOP);
    assert(notes(2));
    unlink(path);                                           /* no file: they sound */
    beep_play(FPVOS_TONE_REC_STOP);
    assert(notes(2));
    printf("fpvos_beep_test: ok\n");
    return 0;
}
