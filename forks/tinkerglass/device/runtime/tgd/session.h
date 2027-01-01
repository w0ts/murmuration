/* What rescue.c shares with session.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef SESSION_H
#define SESSION_H

#include <signal.h>
#include <sys/wait.h>

#include "tgd.h"
#include "modules.h"
#include "../../core/rescue/rescue.h"

/* Host test builds may shorten the timers; device builds use the contract. */
#ifdef TG_HOST
long tmo(const char *env, long dflt);
#define HEALTH_CHECK_MS tmo("TG_TEST_HEALTH_MS", TG_LIMIT_HEALTH_CHECK_S * 1000L)
/* tests: the power is cut when tgd gets here ($TG_TEST_CUT names it) */
void cut_here(const char *at);
/* tests: this step fails when it is among $TG_TEST_FAIL (comma separated) */
int fail_here(const char *at);
/* tests: a child cannot be collected while $TG_ROOT/stuck.<pid> exists, as one stuck in a driver */
pid_t test_waitpid(pid_t pid, int *status, int flags);
#define waitpid test_waitpid
#else
#define HEALTH_CHECK_MS (TG_LIMIT_HEALTH_CHECK_S * 1000L)
#define cut_here(at) ((void)0)
#define fail_here(at) 0
#endif

/* After SIGKILL. More means a driver does not let go of it, and that has no end. */
#define KILL_WAIT_MS 2000

extern volatile sig_atomic_t g_term;   /* init ends this session */
int stop_requested(void);              /* ... or a host does, or the terminal it was started from is gone */
void hold_hangup(int hold);            /* across an exec into the next tgd: SIGHUP waits until that one handles it */

void runf(char *out, size_t n, const char *name);     /* a path in run/ */
void statef(char *out, size_t n, const char *name);   /* a path in state/ */
void set_last_boot(const char *what);
/* A count of one digit in state/. With no room for a new file it goes over the old digit, in the block
 * that is there: a good start must be able to give its count back with a full /data. 0 ok. */
int count_write(const char *p, long v);
/* runram.c: run/ goes into RAM, `*lock` (session.lock, held) with it. 0: it is there; -1: it stays on flash. */
int run_in_ram(int *lock, int boot);
void describe(int status, char *out, size_t n);
void record_crash(const char *why);
void let_ui_settle(long age, const char *who);
long proc_age_ms(pid_t pid);
/* SIGTERM, 3 s, SIGKILL. Always returns: see collect_by. */
void kill_child(pid_t child, const char *who);
/* Collect a child that got SIGKILL, until `deadline` (monotonic ms). One that does not end is left
 * for reap_left; its pid stays taken until then, so it never means another process. */
void collect_by(pid_t child, const char *who, int64_t deadline);
void left_running(pid_t pid);
void reap_left(void);
int64_t kill_deadline(void);
void stop_apps(void);
void stop_services(void);
void restore_stock(const char *why);
/* radioback.c: DJI's radio, when a receiver of ours died and the core with its guard is gone */
void radioback_core(const char *path);         /* the program, of the version that runs */
void radioback_start(void);                    /* once DJI's UI is on its way */
void radioback_wait(void);                     /* at the very end */
pid_t spawn_ui(const char *preload, int expected);
int is_healthy(pid_t child, int expected, char *report, size_t n);
int ui_draws(pid_t child, int expected, char *report, size_t n);      /* healthy, and it has drawn */
enum { POWER_NONE, POWER_REBOOT, POWER_OFF };
int take_power_request(void);
/* run/session. `partial`: not every module of the version runs (rescue), so
 * this session says nothing about the version (tgd_session_healthy). */
void write_session(const char *mode, pid_t ui, int healthy, const char *real, int partial);

/* rescue.c */
/* The version has the menu and what it needs. */
int rescue_installed(const idx_t *x);
/* ... and no earlier rescue is unanswered. */
int rescue_ready(const idx_t *x);
/* Count an entry into rescue. 1: counted, go; 0: no rescue, nothing changed for the UI. */
int rescue_enter(const idx_t *x);
void rescue_first(void);               /* an update: the count, if there is none yet */
int rescue_owed(void);                 /* 1: something of DJI's stays changed until the goggles restart */
/* That said, in a bar over `ui`, DJI's UI with core.display only; then `ui` is watched until the goggles
 * go off, it ends (DJI's plain UI comes) or a host ends the session. Nothing in state/ changes. */
void rescue_word(pid_t ui, int64_t since, int expected, const char *real);
/* A bar over the screen for some seconds: this module does not run. Not while a receiver has the radio. */
void module_word(const char *real, const char *part, const char *why, int instead);
int rescue_clear(void);                /* the count back to 0; -1 when it cannot be written */
int rescue_ask(void);                  /* the menu at the next power-on; -1 when that cannot be written */
/* Was it asked for? Takes the request away: 1 once, and only when it is surely gone. */
int rescue_asked(void);
/* The home screen's receiver request goes: nothing may start a receiver from here on. */
int rescue_drop_want(void);
/* What the menu offers and says; filled before the index is freed. */
typedef struct {
    const char *why;                   /* RESCUE_WHY_* */
    int rehearse;                      /* tried by hand: state/ stays as it is, no choice is carried out */
    char previous[96];                 /* the version to go back to, "" for none */
    int proven;                        /* it is the last one that worked, not only the one before an update */
    char suspect[64];                  /* of the last recorded crash, "" for none */
    int held;                          /* Back may still be down from power-on (start_held): the menu says how it counts again */
    int modules;                 /* some are stored: the menu offers a start without them */
} rescue_info;
void rescue_describe(rescue_info *i, const char *why);
/* The rescue session, from the stopped stock UI on. DJI's UI runs again when it returns, unless the
 * goggles restart. `real`: the version's directory. */
int rescue_run(const char *preload, int expected, const char *real, const rescue_info *info);

#endif
