/*
 * fpvos_hud.h — the reception HUD over the picture: the antennas with their bars, the channel, the level and the goggles' battery.
 *
 * As the Analog mod and OpenOFDM have it: drawn by AnalG3N's renderer (g3_analog_hud.h), shown by core.display as its overlay card (tg_popup.h
 * frames in run/display/overlay), which hides it under DJI's menus and never takes a key. A thread of its own at normal priority looks five
 * times a second, draws only when something shown changed and publishes only the pixels that did. While a home screen shows the readings
 * itself (fpvos_front.h) there is none of it: that one needs the card.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_HUD_H
#define FPVOS_HUD_H

#include <stdint.h>

/* The settings. The numbers are the renderer's */
enum { FPVOS_HUD_OFF, FPVOS_HUD_LEFT, FPVOS_HUD_RIGHT, FPVOS_HUD_CENTER };
enum { FPVOS_HUD_BOTTOM, FPVOS_HUD_MIDDLE, FPVOS_HUD_TOP };
enum { FPVOS_HUD_SMALL, FPVOS_HUD_MEDIUM, FPVOS_HUD_LARGE, FPVOS_HUD_XLARGE };
typedef struct { int side, vpos, size; } fpvos_hud_set;

/* What the receiver knows */
typedef struct {
    unsigned ants;          /* the antennas that are added up, bit 0..3 (RXDFE lanes 0..3) */
    uint32_t levels;        /* fpvos_ant_level() of lanes 0..3, 8 bits each: dBm + 128, 0: not known */
    uint32_t ant_div;       /* S2_FIQ_ANT_DIV_OFF (0 = legacy 4-ant HUD; nonzero = G3 6-ant HUD) */
    uint32_t ant_rssi;      /* S2_FIQ_ANT_RSSI_OFF: ANT0..3 calibrated dBm + 128 (8 bits each) */
    int      video;         /* pictures come */
    int      quality;       /* fpvos_rate_quality() of the last second */
    int      mhz;           /* the channel */
} fpvos_hud_in;

typedef void (*fpvos_hud_sample)(fpvos_hud_in *in, void *ctx);
typedef void (*fpvos_hud_settings)(fpvos_hud_set *set);
/* Both are called on the HUD's thread, the settings once a second */
void fpvos_hud_start(const char *run_root, fpvos_hud_sample sample, void *ctx, fpvos_hud_settings settings);
/* It is to go: without waiting for that; and with (also without the first) */
void fpvos_hud_leave(void);
void fpvos_hud_stop(void);
/* Any thread: the HUD shows a value for the goggles' battery. Without one DJI's own icon stays (preload/stock_osd.c) */
int  fpvos_hud_battery_known(void);

#endif /* FPVOS_HUD_H */
