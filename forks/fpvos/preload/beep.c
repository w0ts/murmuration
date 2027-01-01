/*
 * beep.c — a session's tones (fpvos_beep.h) on the goggles' buzzer.
 *
 * A thread of its own plays them through DJI's BuzzerManager::playBack, as tinkerglass's sounds mod does: nothing is
 * opened or written that DJI's UI does not already, and DJI's own mute and that mod's volume still count (note:
 * playBack routes straight to SoundWithBuzzerPolicy -> gs_buzzer_playback -> pwmchip0/pwm1, bypassing buzzer_play).
 * One tone waits at a time, a newer one takes its place. The setting is read for each.
 *
 * From the N3 fork (apoorv1in).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "fpvos_beep.h"
#include "fpvos_sym.h"
#include "osd.h"
#include "tg_fpvos_contract.h"

static const tg_host *H;
static const char *g_settings = TG_PATH_CONFIG "/" TG_FPVOS_SETTINGS_FILE;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;
static int g_tone, g_on;

static int wanted(void)
{
    char line[256];
    const size_t n = strlen(TG_FPVOS_TONES_KEY);
    int off = 0;
    FILE *f = fopen(g_settings, "re");
    while (f && !off && fgets(line, sizeof line, f)) off = !strncmp(line, TG_FPVOS_TONES_KEY, n) && line[n] == '=' && line[n + 1] == '0';
    if (f) fclose(f);
    return !off;
}

/* The next tone, played. 0: there is no buzzer */
static int play_next(void)
{
    static void *(*get)(void);
    static int (*play)(void *, int hz, int duty, int ms); /* returns when the note is over */
    pthread_mutex_lock(&g_mu);
    while (!g_tone) pthread_cond_wait(&g_cv, &g_mu);
    const int tone = g_tone;
    g_tone = 0;
    pthread_mutex_unlock(&g_mu);
    if (!wanted()) return 1;
    if (!get) *(void **)&get = tg_sym("_ZN13BuzzerManager11getInstanceEv");
    if (!play) *(void **)&play = tg_sym("_ZN13BuzzerManager8playBackEiii");
    void *buzzer = get && play ? get() : NULL;
    if (!buzzer) {
        TG_LOG(H, TG_WARN, "no tones: DJI's buzzer is not there");
        return 0;
    }
    TG_LOG(H, TG_INFO, "tone %d", tone);
    for (const fpvos_note *n = fpvos_tone_notes(tone); n->ms; n++) {
        if (n->duty) play(buzzer, n->hz, n->duty, n->ms);
        else usleep((useconds_t)n->ms * 1000u);
    }
    return 1;
}

static void *beep_thread(void *arg)
{
    (void)arg;
    while (play_next()) { }
    pthread_mutex_lock(&g_mu);
    g_on = 0;
    pthread_mutex_unlock(&g_mu);
    return NULL;
}

void beep_play(int tone)
{
    pthread_mutex_lock(&g_mu);
    if (g_on && tone > FPVOS_TONE_NONE && tone < FPVOS_TONES) {
        g_tone = tone;
        pthread_cond_signal(&g_cv);
    }
    pthread_mutex_unlock(&g_mu);
}

void beep_start(const tg_host *host)
{
    H = host;
    pthread_t t;
    g_on = 1;
    if (pthread_create(&t, NULL, beep_thread, NULL) == 0) pthread_detach(t);
    else g_on = 0;
}
