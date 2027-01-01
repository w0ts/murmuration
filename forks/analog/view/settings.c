// SPDX-License-Identifier: AGPL-3.0-or-later
#include "settings.h"
#include "../gen/tg_analog_contract.h"
#include "../radio_drone.h"
#include <stdio.h>
#include <string.h>

#define MEDIUM 2
static int on(const char *v, int dflt) {
    return v[0] == '1' ? 1 : v[0] == '0' ? 0 : dflt;
}

/* click_filter's 0 and 1 from before it got a third choice: the default, as Settings shows them (tgc_cfg_get) */
static int click_choice(const char *v, int dflt) {
    if (!strncmp(v, "Off", 3)) return 0;
    if (!strncmp(v, "Single", 6)) return 1;
    if (!strncmp(v, "Phase", 5)) return 2;
    return dflt;
}
/* an enum's label (mod.json's options, in G3H_* order) as its index; anything else keeps the default */
static int choice(const char *v, const char *const *labels, int dflt) {
    for (int i = 0; labels[i]; i++) if (!strcmp(v, labels[i])) return i;
    return dflt;
}
static const char *const LEVEL[] = { "Low", "Medium", "High", NULL };
static const char *const HUD_SIDE[] = { "Off", "Left", "Right", "Center", NULL };
static const char *const HUD_VPOS[] = { "Bottom", "Middle", "Top", NULL };
static const char *const HUD_SIZE[] = { "Small", "Medium", "Large", "Extra large", NULL };

/* The drone's value for `key` as one of the labels, or -1. No other than exactly these */
static int of_drone(const char *drone, const char *key, const char *const *labels) {
    char v[24];
    return radio_field(drone, key, v, sizeof v) ? choice(v, labels, -1) : -1;
}

/* What the file says, with each filter's switch and level by themselves: the drone may have one of them */
typedef struct { int noise, grain; } levels_t;

static levels_t settings_file(const char *path, analog_settings_t *s) {
    s->wide = TG_TUNE_WIDE_DEFAULT;
    s->combine = TG_ANTS_DEFAULT;
    s->shape = PIC_SHAPE_43;
    s->cross_colour = 0;
    s->burst_filter = 0;                /* off until it was tried on a weak signal on the goggles */
    s->click_filter = 2;
    s->temporal = 1;
    s->grain = 0;
    s->sharpness = 2;
    s->channel_filter = 1;
    s->weak_recovery = 0;
    s->steady_black = 1;
    s->weak_picture = 1;
    s->flywheel = 1;
    s->hold_lost = 1;
    s->cp_offload = TG_CAPS_CP;
    s->early_start = 0;
    s->scan_beside = SCAN_BESIDE_ON;    /* scan_beside=0 in analog.conf turns it off, from the next start on */
    s->scan_direct = 0;
    s->hud_side = 3;                    /* Center */
    s->hud_vpos = 2;                    /* Top */
    s->hud_size = 1;                    /* Medium */
    levels_t l = { MEDIUM, MEDIUM };
    FILE *f = fopen(path, "r");
    if (!f) return l;
    char line[128];
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n")] = 0;
        char *v = strchr(line, '=');
        if (!v) continue;
        *v++ = 0;
        if (!strcmp(line, "bandwidth"))
            s->wide = !strncmp(v, "20", 2) ? 1 : !strncmp(v, "10", 2) ? 0 : s->wide;
        if (!strcmp(line, "antennas"))
            s->combine = !strncmp(v, "All", 3) ? TG_ANTS_ALL : !strncmp(v, "Two", 3) ? 1 : !strncmp(v, "Best", 4) ? 0 : s->combine;
        if (!strcmp(line, "picture_shape")) s->shape = !strcmp(v, "16:9") ? PIC_SHAPE_169 : !strcmp(v, "Native 2x") ? PIC_SHAPE_2X : !strcmp(v, "Small") ? PIC_SHAPE_SMALL : !strcmp(v, "4:3") ? PIC_SHAPE_43 : s->shape;
        if (!strcmp(line, "click_filter")) s->click_filter = click_choice(v, 2);
        if (!strcmp(line, "channel_filter")) s->channel_filter = on(v, 1);
        if (!strcmp(line, "weak_recovery")) s->weak_recovery = on(v, 0);
        if (!strcmp(line, "steady_black")) s->steady_black = on(v, 1);
        if (!strcmp(line, "weak_picture")) s->weak_picture = on(v, 1);
        if (!strcmp(line, "sync_flywheel")) s->flywheel = on(v, 1);
        if (!strcmp(line, "hold_lost_lines")) s->hold_lost = on(v, 1);
        if (!strcmp(line, "temporal_filter")) s->temporal = on(v, 1);
        if (!strcmp(line, "grain_filter")) s->grain = on(v, 0);
        if (!strcmp(line, "noise_level")) l.noise = 1 + choice(v, LEVEL, MEDIUM - 1);
        if (!strcmp(line, "grain_level")) l.grain = 1 + choice(v, LEVEL, MEDIUM - 1);
        if (!strcmp(line, "sharpness")) s->sharpness = v[0] >= '0' && v[0] <= '4' && !v[1] ? v[0] - '0' : 2;
        if (!strcmp(line, "cp_offload")) s->cp_offload = TG_CAPS_CP ? on(v, 1) : 0;
        if (!strcmp(line, "cross_colour")) s->cross_colour = on(v, 0);
        if (!strcmp(line, "burst_filter")) s->burst_filter = on(v, 0);
        if (!strcmp(line, "early_start")) s->early_start = on(v, 0);
        if (!strcmp(line, "scan_beside")) s->scan_beside = !strcmp(v, "1");
        if (!strcmp(line, "scan_direct")) s->scan_direct = !strcmp(v, "1") ? 1 : !strcmp(v, "2") ? 2 : 0;
        if (!strcmp(line, "hud_side")) s->hud_side = choice(v, HUD_SIDE, 3);
        if (!strcmp(line, "hud_vpos")) s->hud_vpos = choice(v, HUD_VPOS, 2);
        if (!strcmp(line, "hud_size")) s->hud_size = choice(v, HUD_SIZE, 1);
    }
    fclose(f);
    return l;
}

void settings_read_drone(const char *path, const char *drone, int *wide, analog_settings_t *s) {
    static const char *const ONOFF[] = { "0", "1", NULL }, *const WIDTH[] = { "10 MHz", "20 MHz", NULL }, *const SHARP[] = { "0", "1", "2", "3", "4", NULL };
    levels_t l = settings_file(path, s);
    int of_run = drone ? of_drone(drone, "bandwidth", WIDTH) : wide ? *wide : -1;
    if (wide) *wide = of_run;
    if (of_run >= 0) s->wide = of_run;
    if (drone) {
#define OVER(what, key, labels, least) do { const int v = of_drone(drone, key, labels); if (v >= 0) (what) = (least) + v; } while (0)
        OVER(s->temporal, "temporal_filter", ONOFF, 0);
        OVER(l.noise, "noise_level", LEVEL, 1);
        OVER(s->sharpness, "sharpness", SHARP, 0);
        OVER(s->grain, "grain_filter", ONOFF, 0);
        OVER(l.grain, "grain_level", LEVEL, 1);
        OVER(s->cross_colour, "cross_colour", ONOFF, 0);
#undef OVER
    }
    s->temporal *= l.noise;
    s->grain *= l.grain;
}

void settings_read(const char *path, analog_settings_t *s) { settings_read_drone(path, NULL, NULL, s); }

int settings_drone_tone(const char *drone, tone_set_t *t) {
    char v[24];
    long n[3];
    if (!radio_field(drone, "tones", v, sizeof v) || !tone_numbers(v, n, 3)) return 0;
    for (int i = 0; i < 3; i++) if (n[i] < -TONE_MOST || n[i] > TONE_MOST) return 0;
    *t = (tone_set_t){ (int8_t)n[0], (int8_t)n[1], (int8_t)n[2] };
    return 1;
}

void settings_apply(const analog_settings_t *s, int *despike, int *steady, int *calm, int *lowpass, int *follow, int *flywheel, int *hold, int *grain, int *sharp) {
    *despike = s->click_filter;
    *steady = s->steady_black;
    *flywheel = s->flywheel;
    __atomic_store_n(hold, s->hold_lost, __ATOMIC_RELAXED);
    __atomic_store_n(lowpass, s->channel_filter, __ATOMIC_RELAXED);
    __atomic_store_n(follow, s->weak_recovery, __ATOMIC_RELAXED);
    __atomic_store_n(calm, s->temporal, __ATOMIC_RELAXED);
    __atomic_store_n(grain, s->grain, __ATOMIC_RELAXED);
    __atomic_store_n(sharp, s->sharpness, __ATOMIC_RELAXED);
}
