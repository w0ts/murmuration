/*
 * fpvos_ui_air.h - what the fpvOS HUD and menu show of the air unit and its flight controller, read from the same packets as
 * the OSD (ar8030_osd.c), which this does not take part in: the version and info messages as stock and fpvOS show them, the
 * settings report, and the flight controller's answers to the air unit's MSP polls.
 *
 * Derived from apoorv1in/fpvDROID native/ar8030/osd.h (GPL-2.0-or-later) and gehee/kestrel-gnd.
 *
 * Parts of this file are ported from kestrel-gnd, the receiver of fpvOS (https://github.com/gehee/kestrel-gnd):
 * msp/msp_telem.cpp, system/air/unit.hpp, radio/ar8030_link_air.cpp.
 * Copyright (C) 2026 gehee and the kestrel-gnd contributors.
 * Those parts are free software under the GNU General Public License, version 3, as published by the Free
 * Software Foundation, and come WITHOUT ANY WARRANTY; see LICENSES/GPL-3.0-only.txt. Changed for this mod
 * since 2026-12-29.
 *
 * Parts of this file are derived from fpvDROID (https://github.com/apoorv1in/fpvDROID): native/ar8030/osd.h.
 * Copyright (C) 2026 apoorv1in and the fpvDROID contributors.
 * Those parts are free software under the GNU General Public License, version 2 or (at your option) any later
 * version, and come WITHOUT ANY WARRANTY. This mod uses them under version 3; see LICENSES/GPL-3.0-only.txt.
 * Changed for this mod since 2026-12-29.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only AND GPL-2.0-or-later
 */
#ifndef FPVOS_UI_AIR_H
#define FPVOS_UI_AIR_H

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "ar8030_osd.h"

/* The camera settings an air unit applies (its info's cam_ctrl=) */
#define FPVOS_UI_CAM_ROTATE    0x002u
#define FPVOS_UI_CAM_SCENE     0x004u
#define FPVOS_UI_CAM_EV        0x008u
#define FPVOS_UI_CAM_WB        0x010u
#define FPVOS_UI_CAM_SAT       0x020u
#define FPVOS_UI_CAM_CONTRAST  0x040u
#define FPVOS_UI_CAM_SHARPNESS 0x080u
#define FPVOS_UI_CAM_3DNR      0x100u
#define FPVOS_UI_CAM_FOCUS     0x200u
#define FPVOS_UI_CAM_WB_KELVIN 0x400u
#define FPVOS_UI_CAM_WB_LOCK   0x800u
/* all of them but Lock current: what an air unit that lists none has */
#define FPVOS_UI_CAM_UNLISTED  0x7feu

/* What its info says it has (key=1) */
#define FPVOS_UI_AIR_864P144     0x01u
#define FPVOS_UI_AIR_1080P120    0x02u
#define FPVOS_UI_AIR_720P90      0x04u
#define FPVOS_UI_AIR_50FPS       0x08u
#define FPVOS_UI_AIR_PWR400      0x10u
#define FPVOS_UI_AIR_MAXEXP      0x20u
#define FPVOS_UI_AIR_ANTIFLICKER 0x40u

/* Feature bits of its version message */
#define FPVOS_UI_FEAT_CAM_IMU    0x04u /* the camera's IMU samples come with the pictures */
#define FPVOS_UI_FEAT_864P120    0x40u
#define FPVOS_UI_FEAT_PWR_LEVELS 0x80u

typedef struct {
    int      temp_c;    /* AR8030_NO_TEMP if invalid */
    uint16_t power;     /* configured power setting */
    float    dbm;       /* smoothed TSSI dBm, 0 if unreported */
    uint8_t  dbm4;      /* the last one as it came, 1/4 dBm */
    int8_t   low_power; /* 1 = standby/low-power, 0 = normal, -1 = unknown */
    int8_t   camera_off; /* 1: it has switched its camera off for the heat, 0: not, -1 = unknown */
    int8_t   low_setting; /* 1: its setting is low power while disarmed, 0: not, -1 = unknown (type 4, every 2 s) */
    int8_t   encoder;   /* 1: its video encoder runs, -1 = unknown */
    int8_t   paused;    /* 1: it holds the video back until told to start, -1 = unknown */
    uint8_t  no_picture; /* counts reads of the encoder that brought nothing */
    uint8_t  not_sent;   /* counts packets its radio did not take, 0..15 */
    uint8_t  features;   /* kestrel-air's feature bits, from its version message */
    /* from its version message, as stock shows them */
    uint8_t  have_version;
    uint8_t  hw;        /* board-ID version, 0: not said */
    uint16_t sw[3];     /* the stock firmware's version */
    uint32_t chipid;    /* 0: kestrel-air does not give one */
    /* from its settings report */
    uint8_t  have_rf_hw, rf_hw;
    uint8_t  have_prj, prj; /* the model number */
    /* from its info message */
    uint8_t  have_info;
    uint8_t  flags;      /* FPVOS_UI_AIR_* */
    uint8_t  strips;     /* the most strips a picture it sends, 0: not said */
    uint8_t  strips_now; /* and how many it sends now */
    char     camlock[12]; /* the fastest fps its camera can be held at to our timing (command 0x46), empty: not said */
    uint16_t camera;     /* FPVOS_UI_CAM_*: the settings it applies */
    uint16_t board;      /* 482: Lite, 472: Lite+, 4722: Nexus X5, 4861: GT Pro, 0: not said */
    char     model[32], os[24], version[24], radio_fw[16], sensor[24], radio[24], kernel[32];
    char     modes[256]; /* the video modes it runs, "1920x1080@60,...", 4:3 ones too; empty: not said */
    char     fov[192];   /* "1920x1080@60:73,...": the share of the sensor's width each mode takes */
    /* its settings report */
    uint8_t  have_settings;
    int8_t   ev_x10;
    uint8_t  scene, saturation, sharpness, angle, focus, dnr, contrast, fps;
    int16_t  awb;        /* 0: auto, kelvin, -1: locked */
    uint16_t width, height;
    uint8_t  image_ratio, fps1, flicker, strategy;
    uint16_t width1, height1; /* its second channel */
    /* the flight controller's serial data as the air unit sends it on */
    uint32_t serial_frames, serial_bytes;
    uint8_t  serial_live; /* the reader's: frames came since it last looked */
    uint32_t serial_fps, serial_bps; /* the reader's: frames and bytes in its last second */
    uint64_t count;
    uint32_t models;     /* so often its info named the model */
} fpvos_ui_air;

/* The air unit's project number, as fpvOS has them (kestrel-gnd system/air/power.hpp). The P1 Air has none of its own:
 * its info names it. 0: not said */
enum { FPVOS_UI_PRJ_LITE = 4, FPVOS_UI_PRJ_GT_PRO = 5, FPVOS_UI_PRJ_LITE_PLUS = 7, FPVOS_UI_PRJ_NEXUS_X5 = 10, FPVOS_UI_PRJ_P1 = 100 };
static inline int fpvos_ui_air_prj(const fpvos_ui_air *a) {
    if (strstr(a->model, "P1 Air")) return FPVOS_UI_PRJ_P1;
    if (a->have_prj && a->prj) return a->prj;
    switch (a->board) {
    case 482: return FPVOS_UI_PRJ_LITE;
    case 472: return FPVOS_UI_PRJ_LITE_PLUS;
    case 4722: return FPVOS_UI_PRJ_NEXUS_X5;
    case 4861: return FPVOS_UI_PRJ_GT_PRO;
    default: return 0;
    }
}

/* A GT Pro's radio levels are 2 dB under the other Ascents' for the same power: what to add to its dBm */
static inline int fpvos_ui_air_scale_db(const fpvos_ui_air *a) { return fpvos_ui_air_prj(a) == FPVOS_UI_PRJ_GT_PRO ? 2 : 0; }

/* What the flight controller answers to the air unit's MSP polls, where the air unit sends that on. */
#define FPVOS_UI_FC_BATT  1u
#define FPVOS_UI_FC_ALT   2u
#define FPVOS_UI_FC_GPS   4u
#define FPVOS_UI_FC_HOME  8u
#define FPVOS_UI_FC_MODE  16u /* and whether it is armed */
typedef struct {
    unsigned heard;          /* FPVOS_UI_FC_*: came since the reader last cleared this */
    int      cells, pack_mv, amps_ca; /* MSP_BATTERY_STATE; amps in 0.01 A */
    int      alt_dm, speed_kmh, sats, dist_m;
    int      armed;
    char     mode[5];        /* "ACRO", "ANGL", ...; empty: not known yet */
    uint32_t flags;
    uint8_t  have_flags, n_boxes, box[32];
    uint8_t  lists;          /* MSP_BOXIDS: so many came */
    uint8_t  batt_state;     /* MSP_BATTERY_STATE: 1 warning, 2 critical */
} fpvos_ui_fc;

typedef void (*fpvos_ui_msp_cb)(uint16_t cmd, const uint8_t *payload, size_t len, void *ctx);

typedef struct {
    fpvos_ui_air    air;
    fpvos_ui_fc     fc;
    uint8_t         msp_buf[9 + AR8030_MSP_MAX_SIZE];
    size_t          msp_len;
    char            info[1024];  /* an info message so far: it can be longer than a packet */
    size_t          info_len, info_want;
    /* every MSP message with a right checksum, as it came; NULL: nobody wants them. Set after fpvos_ui_air_init(). */
    fpvos_ui_msp_cb on_msp;
    void           *msp_ctx;
} fpvos_ui_parser;

/* The figures the flight controller has on its OSD, by the Betaflight symbol next to each: what the HUD shows of them
 * then changes with the OSD, not with the polls of the same values. -1: not on the screen. */
typedef struct {
    int volt_mv; /* the highest voltage shown: the pack's, where that is on screen, else a cell's */
    int amps_ca; /* 0.01 A */
    int rc_lq;   /* the radio control's link quality, percent */
    int warn;    /* the battery warning on screen: 1 low, 2 critical, 0 none */
} fpvos_ui_figures;
fpvos_ui_figures fpvos_ui_osd_read(const ar8030_osd_screen *s);

void fpvos_ui_air_init(fpvos_ui_parser *p);
/* A packet from the air unit, as ar8030_osd_push() takes it */
void fpvos_ui_air_push(fpvos_ui_parser *p, const uint8_t *data, size_t len);

#endif /* FPVOS_UI_AIR_H */
