/*
 * fpvos_session.h — who has the radio, and the session the menu starts.
 *
 * `fpvos_view session` is a supervisor: it holds run/fpvos/view.lock and runs
 * `fpvos_view join --session` as a child, again when that ends. The child has the lock too (inherited), so it is free only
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
#include "fpvos_hud.h"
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
    FPVOS_END_NO_MODE,      /* the air unit does not send the size of video asked for */
    FPVOS_END_DECODER,      /* the video decoder does not work: counts as a failure */
    FPVOS_END_HOT,          /* the goggles are too hot to transmit */
    FPVOS_END_BLIND,        /* they do not know how hot they are: counts as a failure */
    FPVOS_END_UI,           /* the fpvOS UI hangs over the picture: again without it */
    FPVOS_END_VIEW          /* DJI's camera view does not close, and it has the plane for the picture */
};

/* The radio works and there is no air unit: the receiver begins a new link by itself, with the radio loaded anew. It ends only when that fails, or
 * when a setting has changed that is read at the start only. */
static inline int fpvos_session_relinks(int code) {
    return code == FPVOS_END_NO_AIR_UNIT || code == FPVOS_END_PAIRING || code == FPVOS_END_LOST;
}
/* Whether pairing goes on: not once the air unit was heard and has had its replies */
static inline int fpvos_session_pairs(int pair, int code) { return pair && code != FPVOS_END_LOST && code != FPVOS_END_NO_MODE; }

/* Whether a session that is started to pair may do so now: the note of the last air unit that may be flying (service/fpvos_session.c) */
int fpvos_session_pair_first(void);

#define FPVOS_SESSION_FAILS     4       /* failures in a row before it gives up */
#define FPVOS_SESSION_STEADY_MS 60000   /* a child that ran this long does not count as one */

typedef struct { int fails; } fpvos_session_policy;

/* The child ended with `code`, or was killed by a signal (code < 0). 1: start it again, 0: the end. */
static inline int fpvos_session_again(fpvos_session_policy *p, int code, int64_t ran_ms) {
    switch (code) {
    case FPVOS_END_STOPPED:
    case FPVOS_END_SCREEN:
    case FPVOS_END_VIEW:
        return 0;
    case FPVOS_END_NO_AIR_UNIT:
    case FPVOS_END_PAIRING:
    case FPVOS_END_LOST:
    case FPVOS_END_SETTING:
    case FPVOS_END_NO_MODE:
    case FPVOS_END_HOT:
    case FPVOS_END_UI:
        p->fails = 0;   /* the radio works */
        return 1;
    default:
        if (ran_ms >= FPVOS_SESSION_STEADY_MS) p->fails = 0;
        return ++p->fails < FPVOS_SESSION_FAILS;
    }
}

/* The video decoder has failed at now_us. 1: start it once more, 0: that was too often within a short time */
#define FPVOS_FAULTS   3
#define FPVOS_FAULT_US 60000000u
typedef struct {
    int      n;
    uint64_t last_us; /* 0: none yet */
} fpvos_faults;

static inline int fpvos_fault_again(fpvos_faults *f, uint64_t now_us) {
    f->n = f->last_us && now_us - f->last_us < FPVOS_FAULT_US ? f->n + 1 : 1;
    f->last_us = now_us;
    return f->n <= FPVOS_FAULTS;
}

/* Whether a process holds a lock on the file. */
static inline int fpvos_lock_held(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

/* The same of run/fpvos/view.lock, but not one who only listens: that one writes FPVOS_LOCK_LOOKS into the file once it has the lock, and DJI's UI goes
 * on as if nobody had it. It may do so while the UI's process that TG_FPVOS_LISTENER_FILE names (boot=, pid=) runs: an earlier version took it for a
 * session */
#define FPVOS_LOCK_LOOKS "look"
static inline int fpvos_session_held(const char *path) {
    char who[sizeof FPVOS_LOCK_LOOKS] = "";
    if (!fpvos_lock_held(path)) return 0;
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 1;
    const ssize_t n = read(fd, who, sizeof who - 1u);
    close(fd);
    return n != (ssize_t)(sizeof who - 1u) || strcmp(who, FPVOS_LOCK_LOOKS) != 0;
}

/* A file in run/fpvos. 0, or -1 when it does not fit. */
int fpvos_run_file(char *out, size_t cap, const char *name);

/* The radio core cut the transmitter off for heat, and none has been seen to send again since: a file of the run directory with this boot's id. The
 * receiver notes it the moment it sees it, so that it holds however it ends. was_hot: that, or the session's word (FPVOS_WAS_HOT_ENV). -1: not noted */
int fpvos_was_hot(void);
int fpvos_hot_note(int hot);

/* Take the radio for this process and its children, until they have all ended. -1: *why says who has it. */
int fpvos_radio_claim(const char **why);
/* Whether a process has taken the radio with fpvos_radio_claim(): this one, by the lock it got from the session, or another. */
int fpvos_radio_claimed(void);
/* s2_radio_load_volatile() and s2_radio_stock(), with the note for the preload. */
int fpvos_radio_load(const s2_load_plan *plan, const volatile int *stop);
int fpvos_radio_stock(void);
/* 0: surely nothing of ours is on the radio, so there is nothing to put back. In doubt 1 */
int fpvos_radio_maybe_ours(void);

/* Home's status row. Does nothing before fpvos_session_status_on(). level: signal bars 0..4, -1 none. */
void fpvos_session_status_on(void);
void fpvos_session_status(const char *tone, const char *value, const char *detail, const char *shortv, int level);
/* The HUD shows the goggles' battery: the next status says so, and the preload takes DJI's icon away while the HUD is on the screen */
void fpvos_session_hud_battery(int known);
/* Start the log anew when it is full: run/ is on flash. */
void fpvos_session_log_cap(void);

/* "Low power while disarmed". The power is the session's: fpvos_power_ours.h */
fpvos_air_want fpvos_setting_air(void);
/* The list "Video mode". Returns 1 if one was chosen, 0: it is the default */
int fpvos_setting_video(ar8030_picture_mode *m);
/* "Max MCS", -1: no limit, and "Link profile", FPVOS_PROFILE_* */
int fpvos_setting_max_mcs(void);
int fpvos_setting_profile(void);
/* "Strips", 1: whole pictures, and "Refresh Sync" */
int fpvos_setting_strips(void);
/* "HUD": 1: fpvOS's own HUD and menu */
int fpvos_setting_ui(void);
int fpvos_setting_sync(void);
/* "Reception HUD", "HUD position" and "HUD size" */
void fpvos_setting_hud(fpvos_hud_set *set);
/* A note in the data directory that something is being tried, on flash when this returns; "": it is taken away */
void fpvos_try_note(const char *name, const char *text);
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

/* For the fpvOS UI (fpvos_ui.h): the page's text for `key` ("" if none), writing "key=value" pairs to the page (the writer's pid), and
 * a list's file in the data directory */
const char *fpvos_setting_text(const char *key, char *line, size_t cap);
pid_t fpvos_setting_write(const char *const *pairs, int n);
int fpvos_setting_file(const char *name, const char *text);

int cmd_session(int argc, char **argv);

#endif /* FPVOS_SESSION_H */
