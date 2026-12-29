/*
 * sound_own.h: Home's own sounds on the buzzer that DJI does not have: one when the goggles have started, and one where DJI's
 * UI asks for its recording sound (its player knows no notes for that: sound_who.h). Both are off until somebody wants them,
 * and none is louder than DJI's click. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_SOUND_OWN_H
#define HOME_SOUND_OWN_H

#include "sound_patterns.h"

#define SND_OWN_MOST 100        /* percent of what the notes below have; the volume may make them quieter */

static const snd_note start_two[] = { { 2637, 8, 90 }, { 0, 0, 30 }, { 3520, 8, 160 } };
static const snd_note start_rise[] = { { 2093, 8, 70 }, { 2637, 8, 70 }, { 3136, 8, 70 }, { 4186, 7, 180 } };
static const snd_note start_knock[] = { { 2100, 8, 14 }, { 2100, 4, 14 }, { 0, 0, 90 }, { 2100, 8, 14 }, { 2100, 4, 14 }, { 0, 0, 90 }, { 2800, 8, 14 }, { 2800, 4, 20 } };
static const struct { const char *name; snd_pattern p; } SND_STARTS[] = {       /* as in mod.json's options; anything else: none */
    { "Two notes", SND_P(start_two) }, { "Rise", SND_P(start_rise) }, { "Knock", SND_P(start_knock) },
};

static inline const snd_pattern *snd_start_of(const char *name) {
    for (size_t i = 0; i < sizeof SND_STARTS / sizeof SND_STARTS[0]; i++) if (!strcmp(SND_STARTS[i].name, name)) return &SND_STARTS[i].p;
    return NULL;
}

static const snd_note record_on[] = { { 2637, 8, 60 }, { 3520, 8, 90 } };
static const snd_note record_off[] = { { 3520, 8, 60 }, { 2637, 8, 90 }, { 0, 0, 60 }, { 2637, 8, 90 } };
static const snd_pattern SND_RECORD_ON = SND_P(record_on), SND_RECORD_OFF = SND_P(record_off);

/* DJI's UI asks for its sound of a recording that starts or ends; NULL: for another one */
static inline const snd_pattern *snd_record_of(const char *wav) {
    const char *base = wav ? strrchr(wav, '/') : NULL;
    base = base ? base + 1 : wav ? wav : "";
    return !strcmp(base, "11-StartRecording.wav") ? &SND_RECORD_ON : !strcmp(base, "12-StopRecording.wav") ? &SND_RECORD_OFF : NULL;
}

/* How loud the recording beep is, in percent; 0: silent. all: the volume, and Off, count for it too */
static inline int snd_record_volume(int choice, int volume, int all) {
    if (!all) return SND_OWN_MOST;
    return choice == SND_OFF ? 0 : volume < SND_OWN_MOST ? volume : SND_OWN_MOST;
}

#endif
