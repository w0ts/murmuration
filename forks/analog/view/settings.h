// SPDX-License-Identifier: AGPL-3.0-or-later
/* The picture's settings from mod.json's config: the file the console and `tg config analog` write
 * (key=value, only the keys someone set). The viewer reads it at start and again every second. */
#ifndef ANALOG_SETTINGS_H
#define ANALOG_SETTINGS_H

#include "../tone.h"

#define SETTINGS_FILE "analog.conf"     /* in TG_PATH_CONFIG, as for every mod's config */

enum { PIC_SHAPE_43 = 0, PIC_SHAPE_169 = 1, PIC_SHAPE_2X = 2, PIC_SHAPE_SMALL = 3 };

typedef struct {
    int wide;           /* bandwidth: 20 MHz instead of 10 */
    int shape;          /* picture_shape: PIC_SHAPE_43 (1440x1080), PIC_SHAPE_169 (1920x1080), PIC_SHAPE_2X (1280x960), PIC_SHAPE_SMALL (1024x768) */
    int combine;        /* antennas: 0 the best one, 1 the best two combined, 2 all four combined */
    int click_filter;   /* fm_cvbs_demod's CVBS_CLICK_*: off, single samples (despike), phase impulses */
    int channel_filter; /* four antennas: a low-pass on the combined I/Q before its phase (iqlp.h) */
    int weak_recovery;  /* four antennas at 20 MHz: follow the carrier at a weak signal (follow.h) */
    int steady_black;   /* each line takes the smoothed blanking level (fm_cvbs_demod's steady_black) */
    int weak_picture;   /* the decoder's bandwidth follows the noise (fm_cvbs_demod's weak_field; no_weak when off) */
    /* 0 to 3, off to high. Each is two settings in the file: the switch as it always was, so that an older version reads it rightly,
     * and beside it the level, which counts while the switch is on */
    int temporal;       /* temporal_filter, noise_level: mix still parts of the picture with the frame before (field_calm) */
    int grain;          /* grain_filter, grain_level: grain out of the level parts of a noisy picture (field_grain) */
    int sharpness;      /* 0 to 4, SHARP_AS_IS: as it came (field_sharp) */
    int flywheel;       /* line and field flywheel (fm_cvbs_demod's flywheel) */
    int hold_lost;      /* lines with nothing of the picture left show the frame before's (field_calm) */
    int cross_colour;   /* NTSC: soften and halve the colour where a line's luma differs from the line before's (cross_colour()) */
    int burst_filter;   /* the decoder's burst_cap: a short burst of another transmitter is no field sync */
    int cp_offload;     /* four antennas: run MRC on Sparrow2 CP core (IQP_F_CP_OFFLOAD) */
    int early_start;    /* the picture's program gets ready while the radio loads (ready.h). Off until it was tried; not in mod.json */
    /* The scanners of side.h, for the Goggles 3, not in mod.json. The direct one is off until it was tried. They count when the service starts (side_switch.h) */
    /* 0: neither scanner of side.h is ever started, whatever analog.conf says. It is not proven that a word the radio chip misses cannot
     * switch on a transmitter of chip 0 (2026-12-31) */
#define SCAN_BESIDE_ON 0
    int scan_beside;    /* 1: chip 0 looks at the other channels while a picture runs and the channel panel is open */
    int scan_direct;    /* the search tunes the chips itself: 1 both on one channel, 2 each on its own */
    /* the reception HUD (hud.c), g3_analog_hud.h's G3H_* values */
    int hud_side, hud_vpos, hud_size;
} analog_settings_t;

/* Defaults for what the file does not say, or when there is no file */
void settings_read(const char *path, analog_settings_t *s);
/* The same, with what the drone that is on keeps for itself over it: `drone` is run/radio/drone's text (radio_drone.h), NULL: there is none for
 * us. Bandwidth, noise reduction, sharpness, grain filter and cross-colour; one that cannot be is as in the file, alone.
 * `wide`: the bandwidth that this run has from the drone, -1 before the first call. Without a text it stays: the picture does not start again
 * because a file went. NULL: not kept */
void settings_read_drone(const char *path, const char *drone, int *wide, analog_settings_t *s);
/* The drone's brightness, contrast and colour. 0: it has none, or they are none */
int settings_drone_tone(const char *drone, tone_set_t *t);
void settings_apply(const analog_settings_t *s, int *despike, int *steady, int *calm, int *lowpass, int *follow, int *flywheel, int *hold, int *grain, int *sharp);
#endif
