/* tgd — tinkerglass launcher, supervisor and installer.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef TGD_H
#define TGD_H

#include <stdio.h>

#include "tgc.h"
#include "index.h"
#include "plat.h"

#ifndef TG_BUILD_VERSION
#define TG_BUILD_VERSION "dev"
#endif

/* Real path of a contract path, or of a file in a contract dir. */
#define P(buf, abs) tgc_path((buf), sizeof(buf), (abs))
#define PJ(buf, dir, name) tgc_join((buf), sizeof(buf), (dir), (name))

/* Print {"ok":false,"error":...} and return 1. */
int tgd_fail(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

/* The status as the control protocol has it (TgdStatus); error set when the state is not
 * readable from this domain (state.c). */
struct _tinkerglass_control_v1_TgdStatus;
void tgd_status_fill(struct _tinkerglass_control_v1_TgdStatus *st);
/* "boot" or "start" for a SessionMode, as run/session has it; "" for none. */
const char *tgd_session_mode(int mode);
/* Load the index of the current version. 0 ok. */
int tgd_load_current(idx_t *x, char *err, int errlen);
/* Name of the directory `current` points to (no path), "" if there is none. -1 if unreadable. */
int tgd_current_dir(char *out, int n);
/* The installed version's directory as a real path; -1 when nothing is installed. */
int tgd_version_path(char *out, size_t n);
/* Build properties joined, for the "build changed since install" check. */
void tgd_build_id(char *out, int n);
/* 1 while the vendor root is the RAM install tmpfs (state.c). */
int tgd_is_ram(void);
/* The lock between an install and a session that picks its version: a descriptor, -1 on error. */
int tgd_lock_vendor(int flags);
int tgd_session_healthy(const char *dir);
/* Ask a running session to stop and wait. 0 when stopped (or none ran). */
int tgd_session_stop(int timeout_ms);
/* tgd_session_stop, then the stock UI back if it isn't running. 0 when stopped. */
int tgd_stop_to_stock(void);
/* Ask for a reboot or the power button's power-off; 0 when taken. */
int tgd_power_reboot(void);
int tgd_power_off(void);
/* How long the session may need to wait before stopping a dji_glasses (session.c). */
long tgd_ui_settle_ms(void);
/* How long a stop may take: a UI that just started settles first (up to tgd_ui_settle_ms),
 * then apps (3 s), the UI (3 s and 2 after SIGKILL), the core processes (their 5 s run meanwhile; 2 after
 * SIGKILL), the hub's stopper (3 and 2) and the services of a killed core (4). The hosts wait
 * longer than this (link.ts TIMEOUTS.stop). */
#define TGD_STOP_WAIT_MS ((int)tgd_ui_settle_ms() + 20000)

/* Directory tree (tree.c). tree_dir: 0 ok, 1 mode/label not fixable (why set),
 * -1 missing / not a directory. */
int tree_dir(const char *real, mode_t mode, const char *label, int create, int check_only, char *why, size_t n);
/* Create/repair the data tree (+ per-mod dirs of x, may be NULL). 0 ok, 1 warning in err, -1 error, or TREE_OWED. */
#define TREE_OWED 2             /* only folders run/<dir> are missing, and cannot be made */
int tgd_tree_ensure(const idx_t *x, char *err, int n);
/* Same, read-only. */
int tgd_tree_check(const idx_t *x, char *err, int n);

/* The core processes (cores.c): core.hub's, core.link's and the core that runs the services,
 * started and supervised by the session. */
typedef struct tgd_core {
    const char *name;          /* for the log: "hub", "link", "core" */
    char path[TGC_PATH_MAX];   /* <resolved version dir>/TG_FILE_HUB, TG_FILE_LINK or TG_FILE_CORE */
    char argv0[64];
    char arg[TGC_PATH_MAX];    /* its one argument, "" for none (the link: the version dir) */
    int enabled;               /* the index lists it, and the session isn't ending */
    int oom;                   /* its score when memory runs out (tg_oom.h), 0: as tgd's */
    int imu_stopper;           /* the hub: run its MCU stopper if it left the IMU marker */
    pid_t pid;                 /* 0 = not running */
    int64_t started, next, term_at;
    long backoff_ms;
} tgd_core;
#define TGD_CORES 3
typedef struct tgd_cores { tgd_core c[TGD_CORES]; } tgd_cores;
void cores_setup(tgd_cores *s, const char *version_dir, const idx_t *x);
void cores_poll(tgd_cores *s);    /* start when due, notice a death (never blocks) */
void cores_term(tgd_cores *s);    /* SIGTERM, no more restarts (never blocks) */
void cores_term_starters(tgd_cores *s);  /* those that start programs: before the menu's apps are stopped */
/* wait, kill what is left, run the IMU stopper if needed (bounded). 1: the core was killed (stop_services) */
int cores_finish(tgd_cores *s);
int cores_is_core(const char *base);  /* the binary name of a core process or of a service, which the core stops (not an app of the menu) */

/* rescue_try: rescue mode now, by hand, to try it: no counter, no choice is carried out (rescue.c) */
int cmd_session(int boot, int detach, int handover, int rescue_try);
/* selinux.c: clear the kernel's enforce flag (`tgd boot`, the host's server over ADB); `who` names
 * the caller in the log (component and prefix). 0 when the write was done, -1 (logged) when no known address matched. */
int selinux_permissive(const char *comp, const char *who);
/* 1 enforcing, 0 permissive, -1 unknown (selinux.c) */
int selinux_enforcing(void);
int cmd_commit(const char *stage, int ram, const char *id);
int cmd_finalize(const char *expect, const char *id, int arm);
/* arm/disarm boot start; -1 with err */
int tgd_arm(int on, char *err, size_t n);
int cmd_rollback(const char *from, const char *id, const char *to);
/* The proven version kept beside `cur` on /vendor for rescue, "" for none. */
void tgd_kept_version(const char *cur, char out[96]);
/* 1: every file that version's index lists is there, with its size, hash, mode and label. Reads them all. */
int tgd_whole(const char *dir, char *why, size_t n);
int cmd_uninstall(int purge);
int cmd_leave_ram(void);
/* usb.c: the tinkerglass USB mode */
void usb_mode_start(void);   /* boot sessions: enter the mode if enabled; never blocks */
int usb_mode_enabled(void);  /* the setting (on unless state/usb_mode says off) */
int usb_mode_active(void);   /* the gadget is bound in the mode now, under either name */
int usb_old_rc_loaded(void); /* init still runs a boot.rc from before this USB layout */
void usb_card_apply(int ours);  /* who gets the SD card at the cable: as chosen (1), or DJI's way (0) */
void usb_card_start(void);      /* the same for a session that no boot started: one that is lent already is watched, beside */
int cmd_usb(const char *arg, const char *card);  /* tgd usb [on|off|switch|card [goggles|computer|once]] */

#endif
