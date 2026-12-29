/* How the buttons sound. The notes, the sets and the volume are the goggles' own (mods/home/preload, sound_patterns.h and sound_own.h, from
 * tinkerglass, by Zuim); this is what is left of sound.c and of core.display's uisound.h without DJI's buzzer. "Original", which is DJI's,
 * is not in the demo. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "sound_own.h"
#include "tgc.h"

#define SHOWN __attribute__((used, visibility("default")))
enum { NOTES = 16 };

/* How many notes there are, and of each: hertz, percent of its time that it is on (0: a rest), ms */
static int32_t g_notes[1 + 3 * NOTES];

static const int32_t *give(const snd_pattern *p, int volume) {
    if (!p) return NULL;
    const int n = p->count < NOTES ? p->count : NOTES;
    g_notes[0] = n;
    for (int i = 0; i < n; i++) {
        g_notes[1 + 3 * i] = p->n[i].hz;
        g_notes[2 + 3 * i] = snd_duty(p->n[i].duty, volume);
        g_notes[3 + 3 * i] = p->n[i].ms;
    }
    return g_notes;
}

typedef struct { int choice, volume, record; const snd_pattern *start; } chosen;

static chosen settings(void) {
    char v[32];
    chosen c = { .choice = snd_choice(tgc_cfg_get("home", "sound", v, sizeof v) > 0 ? v : SND_CHOICE_DEFAULT), .volume = SND_VOL_DEFAULT };
    if (tgc_cfg_get("home", "volume", v, sizeof v) > 0) c.volume = atoi(v);
    if (c.volume < SND_VOL_MIN) c.volume = SND_VOL_MIN;
    if (c.volume > SND_VOL_MAX) c.volume = SND_VOL_MAX;
    c.record = tgc_cfg_get("home", "record_beep", v, sizeof v) > 0 && strcmp(v, "0") != 0;
    c.start = tgc_cfg_get("home", "start_sound", v, sizeof v) > 0 ? snd_start_of(v) : NULL;
    return c;
}

/* What Home's datagram asks for. NULL: nothing is to be heard */
SHOWN const int32_t *page_sound(int what) {
    const chosen c = settings();
    const char *wav = what == 'm' ? "15-MoveFocus.wav" : what == 's' ? "2-ButtonAndSelectBox.wav" : what == 'b' ? "4-Back.wav" : NULL;
    const snd_pattern *p = NULL;
    return snd_decide(c.choice, c.volume, wav, 0, &p) == SND_PLAY ? give(p, c.volume) : NULL;
}

/* Now and then: a sound that was just chosen, or another volume, is heard once */
SHOWN const int32_t *page_sound_chosen(void) {
    static chosen was;
    static int begun;
    const chosen c = settings(), before = was;
    was = c;
    if (!begun) { begun = 1; return NULL; }
    const int own = c.volume < SND_OWN_MOST ? c.volume : SND_OWN_MOST;
    if (c.start && c.start != before.start) return give(c.start, own);
    if (c.record && !before.record) return give(&SND_RECORD_ON, own);
    if ((c.choice == before.choice && c.volume == before.volume) || c.choice == SND_OFF) return NULL;
    return give(&snd_set_of(c.choice)->p[SND_SELECT], c.volume);
}
