/*
 * fpvos_session.h — who has the radio, and the session the menu starts.
 *
 * `fpvos_view session` is a supervisor: it holds run/fpvos/view.lock and runs
 * `fpvos_view join --session` as a child, again and again while the air unit is away. It is a process of its own because
 * the hardware decoder cannot be closed within one. The child has the lock too (inherited), so it is free only
 * when nothing of ours can be transmitting any more.
 *
 * run/fpvos/radio holds the boot id from before the radio is loaded until DJI's firmware is back on it. The file
 * without the lock means that a session was killed: the preload then runs `fpvos_view stock` (preload/guard.c).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_SESSION_H
#define FPVOS_SESSION_H

#include <fcntl.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/file.h>
#include <unistd.h>

#include "ar8030_stream.h"
#include "fpvos_air.h"
#include "fpvos_air_set.h"
#include "s2_loader.h"

/* Exit codes of `join --session`: why it ended. */
enum {
    FPVOS_END_STOPPED = 0,
    FPVOS_END_RADIO = 20,   /* the radio could not be loaded or tuned */
    FPVOS_END_STREAM,       /* the radio stopped working */
    FPVOS_END_NO_AIR_UNIT,
    FPVOS_END_PAIRING,      /* the air unit is in pairing mode */
    FPVOS_END_LOST,
    FPVOS_END_SCREEN,       /* no picture possible, so nothing to transmit for */
    FPVOS_END_SETTING,      /* a setting has changed that it cannot change to */
    FPVOS_END_REFUSED,      /* another receiver of ours has the radio: it was not touched */
    FPVOS_END_NO_MODE,      /* the air unit does not send the size of video asked for */
    FPVOS_END_HOT,          /* the goggles are too hot to transmit */
    FPVOS_END_BLIND         /* they do not know how hot they are */
};

#define FPVOS_SESSION_FAILS     4       /* failures in a row before it gives up */
#define FPVOS_SESSION_STEADY_MS 60000   /* a child that ran this long does not count as one */

typedef struct { int fails; } fpvos_session_policy;

/* The child ended with `code`, or was killed by a signal (code < 0). 1: start it again, 0: the end. */
static inline int fpvos_session_again(fpvos_session_policy *p, int code, int64_t ran_ms) {
    switch (code) {
    case FPVOS_END_STOPPED:
    case FPVOS_END_SCREEN:
    case FPVOS_END_REFUSED:
        return 0;
    case FPVOS_END_NO_AIR_UNIT:
    case FPVOS_END_PAIRING:
    case FPVOS_END_LOST:
    case FPVOS_END_SETTING:
    case FPVOS_END_NO_MODE:
    case FPVOS_END_HOT:
        p->fails = 0;   /* the radio works */
        return 1;
    default:
        if (ran_ms >= FPVOS_SESSION_STEADY_MS) p->fails = 0;
        return ++p->fails < FPVOS_SESSION_FAILS;
    }
}

/* Whether a process holds a lock on the file. */
static inline int fpvos_lock_held(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

/* A file in run/fpvos. 0, or -1 when it does not fit. */
int fpvos_run_file(char *out, size_t cap, const char *name);

/* The radio core cut the transmitter off for heat, and none has been seen to send again since: run/fpvos/hot with this boot's id. The receiver
 * notes it the moment it sees it, so that it holds however it ends. was_hot: that, or the session's word (FPVOS_WAS_HOT_ENV). -1: not noted */
int fpvos_was_hot(void);
int fpvos_hot_note(int hot);

/* Take the radio for this process and its children, until they have all ended. -1: *why says who has it. */
int fpvos_radio_claim(const char **why);
/* Whether a process has taken the radio with fpvos_radio_claim(): this one, by the lock it got from the session, or another. */
int fpvos_radio_claimed(void);
/* s2_radio_load_volatile() and s2_radio_stock(), with the note for the preload. */
int fpvos_radio_load(const s2_load_plan *plan, const volatile int *stop);
/* (both ways back do nothing after a refused load) */
int fpvos_radio_stock(void);
/* 1: the last load did not begin, another receiver of ours had the radio */
int fpvos_radio_refused(void);
/* The way out of a session: as fpvos_radio_stock(), but when another receiver of ours comes next the radio is left to that, at rest (radio_between.h) */
int fpvos_radio_leave(void);
/* Our firmware may be on the radio: that note is there, from this start of the goggles */
int fpvos_radio_taken(void);

/* In a receiver of a session: that session (process `parent`) was killed, and the radio stays ours for the home screen's next request */
int fpvos_session_crashed(int session, int parent);

/* Home's status row. Does nothing before fpvos_session_status_on(). level: signal bars 0..4, -1 none. */
void fpvos_session_status_on(void);
void fpvos_session_status(const char *tone, const char *value, const char *detail, const char *shortv, int level);
/* The same for the home screen (fpvos_home.h), where there is one: a picture or none, and the bars. 1: not yet, ask again.
 * _ended(): it is told nothing more. */
int fpvos_session_picture(int channel, int video, int level);
/* Every round: 1, 0, or -1 not known (radio_status.h). A change is said at once, with the picture as it was said last */
void fpvos_session_armed(int armed);
void fpvos_session_picture_ended(void);
/* Start the log anew when it is full: run/ is on flash. */
void fpvos_session_log_cap(void);

/* The setting "Max bandwidth", MHz */
int fpvos_setting_width(void);
/* "VTX control", off as delivered: without it the air unit is told its power and low power, and nothing of what follows here */
int fpvos_setting_control(void);
/* With it, and without a home screen: the link may change its channel (fpvos_channels.h) */
int fpvos_channel_moves(void);
/* "Record while armed", off as delivered */
int fpvos_setting_auto_record(void);
/* "VTX power" and "Low VTX power while disarmed" */
int fpvos_setting_power(void);
fpvos_air_want fpvos_setting_air(void);
/* The list "Video mode". Returns 1 if one was chosen, 0: it is the default */
int fpvos_setting_video(ar8030_picture_mode *m);
/* 1: the air unit is to be asked for that one, 0: what it sends is shown */
int fpvos_setting_asks_video(ar8030_picture_mode *m);
/* "Max MCS", -1: no limit, and "Link profile", FPVOS_PROFILE_* */
int fpvos_setting_max_mcs(void);
int fpvos_setting_profile(void);
/* "Strips", 1: whole pictures, and "Refresh Sync" */
int fpvos_setting_strips(void);
int fpvos_setting_sync(void);
/* A try with so many strips begins (0: it went well), kept on flash: should a decoder take the goggles with it, the next start knows. Then
 * fpvos_strips_tried() returns 1 until another number is chosen */
void fpvos_strips_try(int strips);
int fpvos_strips_tried(int strips);
/* The air unit's camera, encoder and rate choice, by FPVOS_SET_* (fpvos_air_set.h) */
void fpvos_setting_air_set(int32_t want[FPVOS_SETS]);

/* The settings that belong to one air unit (fpvos_unit.h): have the page and the lists hold this one's. Returns 0: they do, 1: `*writer` is
 * changing the page, to be waited for and then told to fpvos_unit_done(), -1: it does not work, they stay as they are */
int fpvos_unit_use(const uint8_t air[4], pid_t *writer);
int fpvos_unit_done(const uint8_t air[4]);

/* The user, or the home screen by way of the preload, wants what runs to end. Once per wish. */
int fpvos_session_left(void);

int cmd_session(int argc, char **argv);

#endif /* FPVOS_SESSION_H */
