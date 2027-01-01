/*
 * fpvos_ui.h — the fpvOS UI of a session: its HUD, menu and Stats screen over the video, on the goggles' buttons. One thread
 * draws; the receiver feeds it what it knows and asks it what is to be done. Settings stay on the settings page: the menu
 * reads and writes that, and the session's own code takes it to the air unit.
 *
 * With the UI off, fpvos_ui_start() returns NULL, and every call does nothing with that.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_UI_H
#define FPVOS_UI_H

#include <stddef.h>
#include <stdint.h>

#include "ar8030_osd.h"
#include "fpvos_latency.h"
#include "fpvos_osd_link.h"
#include "fpvos_power_ours.h"
#include "video_out.h"

typedef struct fpvos_ui fpvos_ui;

/* What the receiver knows of the link, as the UI asks for it some times a second */
typedef struct {
    int      linked, pairing;
    int      can_send;      /* this receiver transmits, or will once it hears an air unit */
    int      pair_no;       /* the last air unit may be flying: no pairing yet (fpvos_pair_may()) */
    int      searching;     /* the other channels are being listened on, as the menu asked */
    int      fc_why;        /* FPVOS_FC_*, while linked */
    int      channel_held, width_held; /* a choice waits until it is known to be disarmed */
    int      strips_failed; /* a number of strips that is not tried again, 0: none */
    int      quality;       /* 0..100 */
    int      kbps, fps;     /* of the video, over the last second */
    int      latency_ms;    /* -1: not known */
    int      mcs;           /* as named, -99: not known */
    int      width_mhz;     /* 0: not known */
    int      channel, mhz;
    int      video_width, video_height, video_fps; /* of the pictures coming in, 0: none yet */
    uint32_t lost;          /* pictures lost so far */
    uint32_t peer;          /* the paired air unit's address, 0: not known */
    uint64_t last_video_us; /* CLOCK_MONOTONIC, 0: none yet */
} fpvos_ui_link;

typedef struct {
    fpvos_video_out *video;
    fpvos_osd_link  *osd;       /* the buzzer is on the preload's side */
    const char      *data_dir, *run_root;
    fpvos_ours      *mine;      /* power and bandwidth */
    void           (*sample)(fpvos_ui_link *link, void *ctx);
    void           (*act)(int what, void *ctx); /* FPVOS_UI_DO_*, from the UI's thread */
    void           (*latency)(void *ctx); /* hand the pictures shown since the last call to fpvos_ui_picture() */
    void            *ctx;
} fpvos_ui_cfg;

/* What the receiver is to do for the menu */
enum {
    FPVOS_UI_DO_NOTHING,
    FPVOS_UI_DO_STOP,    /* end the session */
    FPVOS_UI_DO_RESTART, /* start the video anew: Picture Size */
    FPVOS_UI_DO_PAIR,    /* open the pairing window */
    FPVOS_UI_DO_UNPAIR,  /* close it */
    FPVOS_UI_DO_SEARCH,  /* look for the air unit on the other channels now; only listens */
};

/* The Picture Size that is kept, percent. The video output is given it before it opens. */
int fpvos_ui_picture_size(const char *data_dir);

/* NULL if the "HUD and menu" setting says no, or there are no fonts or no screen layer. Also, but for the Goggles N3, where it has long run: if it
 * went wrong before. A note in the data directory from before the layer opens until it has drawn for FPVOS_UI_PROVEN_US stays when that takes the
 * goggles down: not again then until the setting was another one. FPVOS_UI=off is the supervisor's, after a crash. */
#define FPVOS_UI_PROVEN_US 10000000u
#define FPVOS_UI_ENV       "FPVOS_UI"
fpvos_ui *fpvos_ui_start(const fpvos_ui_cfg *cfg);
/* before the video output is closed. -1: its thread hangs, and may still use all of that: only the program may end */
int fpvos_ui_stop(fpvos_ui *ui);
/* The thread has not come round for FPVOS_UI_HUNG_US: what it drew last stays on the screen */
#define FPVOS_UI_HUNG_US 5000000u
enum { FPVOS_UI_RUNS, FPVOS_UI_STILL /* old figures beside the picture */, FPVOS_UI_COVERS /* its idle screen, over a picture that comes */ };
int fpvos_ui_hangs(const fpvos_ui *ui, uint64_t last_video_us, uint64_t now_us);
/* the flight controller armed (1), disarmed (0), or nothing says (-1), nor did in the last 3 s */
int fpvos_ui_armed(const fpvos_ui *ui);
/* 1: LEAD TIGHT is chosen in the menu */
int fpvos_ui_lead_tight(const fpvos_ui *ui);

/* The flight controller's OSD, and the air unit's messages as they come on the OSD port */
void fpvos_ui_osd(fpvos_ui *ui, const ar8030_osd_screen *screen);
void fpvos_ui_air_bytes(fpvos_ui *ui, const uint8_t *data, size_t len);
/* A picture reached the screen: `one` as fpvos_lat_take() gave it, at `shown_us` on the air unit's clock */
void fpvos_ui_picture(fpvos_ui *ui, const fpvos_lat_one *one, uint64_t shown_us, uint32_t lost);
/* A picture as it came (Annex B), taken at time_us: for the camera stream recorder, and the camera IMU's message in it moves
 * the Dynamic HUD. 1: the recorder waits for a keyframe to begin with. */
int fpvos_ui_au(fpvos_ui *ui, const uint8_t *annexb, size_t len, int keyframe, uint64_t time_us);
/* Before the video output is opened: Picture Size and the Stats screen's box, if this UI is going to be used */
void fpvos_ui_video_prepare(const char *data_dir);
/* 1: the menu has this tone (FPVOS_TONE_*) switched off */
int fpvos_ui_quiet(const fpvos_ui *ui, int tone);
/* 1: there is no UI, or it gave up: DJI's is to be shown */
int fpvos_ui_gone(const fpvos_ui *ui);
/* 1: another program reads the buttons (fpvos_front.h) and has a menu of its own: they do nothing here, and the HUD is all there is. Once it had them
 * the menu stays shut until the receiver ends: if that program ends or hangs only BACK works, which leaves. Again and again, from any thread */
void fpvos_ui_others_keys(fpvos_ui *ui, int on);

#endif /* FPVOS_UI_H */
