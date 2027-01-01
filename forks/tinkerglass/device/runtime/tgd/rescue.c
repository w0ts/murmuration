/*
 * Rescue mode: what a boot shows when the normal start failed twice, Back was held or the home screen
 * asked for it (state/rescue_next, taken away before anything else happens). DJI's UI with
 * only the loader and core.display, and one small program with a menu (device/core/rescue). No mods,
 * no hub, no link, no USB mode.
 *
 * It must never loop. state/rescue_tries counts an entry before anything of it runs, and only an
 * answer takes the count back: a choice in the menu, a joystick press once the UI is healthy, a
 * host. "The menu program says it draws" is not one, as a black screen says the same. While the
 * count is not a readable 0 there is no rescue: such a boot leaves DJI's UI alone, as before rescue
 * existed. In rescue nothing is restarted; the first thing that goes wrong brings DJI's UI back.
 *
 * The menu's choices write the state for the next boot and restart the goggles, so every way back
 * into the mods passes all boot gates and is counted there.
 *
 * `tgd start --rescue` rehearses it without a restart, from a RAM install too: the same UI, menu and
 * watching, but nothing in state/ changes and every choice only ends in DJI's UI.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE      /* pipe2 */
#endif
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/wait.h>
#include <unistd.h>

#include "session.h"
#include "boot.h"
#include "faststart.h"

#ifdef TG_HOST
#define STALL_MS tmo("TG_TEST_RESCUE_STALL_MS", TG_LIMIT_RESCUE_STALL_MS)
#define REBOOT_MS tmo("TG_TEST_RESCUE_REBOOT_MS", TG_LIMIT_RESCUE_REBOOT_MS)
#define ROLLBACK_MS tmo("TG_TEST_ROLLBACK_MS", TG_LIMIT_RESCUE_ROLLBACK_MS)
#else
#define STALL_MS TG_LIMIT_RESCUE_STALL_MS
#define REBOOT_MS TG_LIMIT_RESCUE_REBOOT_MS
#define ROLLBACK_MS TG_LIMIT_RESCUE_ROLLBACK_MS
#endif

/* ---- the state on disk ---------------------------------------------------- */

/* Written, synced and read back: what is not surely on disk does not count. */
static int store_count(const char *name, long v) {
    char p[TGC_PATH_MAX], dir[TGC_PATH_MAX];
    statef(p, sizeof p, name);
    P(dir, TG_PATH_STATE);
    if (count_write(p, v) == 0 && tgc_fsync_dir(dir) == 0 && tgc_read_long(p, -1) == v) return 0;
    tgc_log('E', "tgd", "cannot write %s: %s", name, strerror(errno));
    return -1;
}

int rescue_clear(void) { return store_count(TG_FILE_RESCUE_TRIES, 0); }

/* The version before may have known no rescue. Without a count there is none, and that would be so
 * when this version's first start fails before anyone settled it. One that is there stays as it is. */
void rescue_first(void) {
    char p[TGC_PATH_MAX];
    statef(p, sizeof p, TG_FILE_RESCUE_TRIES);
    if (access(p, F_OK) < 0 && errno == ENOENT) rescue_clear();
}

static int remove_file(const char *p) {
    if (unlink(p) == 0 || errno == ENOENT || errno == ENOTDIR) return 0;
    tgc_log('E', "tgd", "cannot remove %s: %s", p, strerror(errno));
    return -1;
}

int rescue_drop_want(void) {
    char want[TGC_PATH_MAX];
    runf(want, sizeof want, TG_FILE_RADIO_WANT);
    return remove_file(want);
}

int rescue_ask(void) { return store_count(TG_FILE_RESCUE_NEXT, 1); }

int rescue_asked(void) {
    char p[TGC_PATH_MAX], dir[TGC_PATH_MAX];
    statef(p, sizeof p, TG_FILE_RESCUE_NEXT);
    if (!tgc_exists(p)) return 0;
    P(dir, TG_PATH_STATE);
    /* one that stays would ask at every power-on */
    return remove_file(p) == 0 && tgc_fsync_dir(dir) == 0;
}

int rescue_installed(const idx_t *x) {
#ifdef TG_FLAT
    (void)x;             /* the menu is only tried on the Goggles 3 */
    return 0;
#else
    char menu[TGC_PATH_MAX];
    int display = 0;
    for (int i = 0; i < x->npreload; i++) display |= !strcmp(x->preload[i], TG_FILE_CORE_DISPLAY);
    PJ(menu, TG_PATH_CURRENT, TG_FILE_RESCUE);
    return display && idx_find(x, TG_FILE_RESCUE) && access(menu, X_OK) == 0;
#endif
}

int rescue_ready(const idx_t *x) {
    char p[TGC_PATH_MAX];
    statef(p, sizeof p, TG_FILE_RESCUE_TRIES);
    return rescue_installed(x) && tgc_read_long(p, 1) == 0;
}

int rescue_enter(const idx_t *x) {
    if (!rescue_ready(x)) {
        tgc_log('W', "tgd", "boot: no rescue (none installed, or the last one was not answered)");
        return 0;
    }
    if (rescue_drop_want() < 0 || store_count(TG_FILE_RESCUE_TRIES, 1) < 0) return 0;
    cut_here("rescue-counted");
    return 1;
}

/* ---- what the menu says ---------------------------------------------------- */

/* The version an unsettled install replaced (its receipt names it), else the proven one kept beside
 * a settled one, if `tgd rollback-from` would take it. */
static void find_previous(rescue_info *i) {
#ifdef TG_FLAT
    (void)i;                     /* one set of files, no rescue */
#else
    char p[TGC_PATH_MAX], line[256], dir[96], prev[96] = "", cur[96], why[300];
    PJ(p, TG_PATH_STATE, TG_FILE_INSTALL_ID);
    if (tgd_current_dir(cur, sizeof cur) < 0) {
        tgc_log('W', "tgd", "rescue: cannot read current (%s): no earlier version offered", strerror(errno));
        return;
    }
    if (tgc_read(p, line, sizeof line) <= 0 || sscanf(line, "%*s %*s %95s %95s", dir, prev) != 2 || strcmp(dir, cur) ||
        prev[0] != 'v' || !strcmp(prev, cur) || !tgc_valid_token(prev, sizeof prev - 1)) prev[0] = 0;
    if (!prev[0]) {
        tgd_kept_version(cur, prev);
        i->proven = 1;
    }
    if (!prev[0]) {
        tgc_log('I', "tgd", "rescue: no earlier version is kept beside %s: none offered", cur);
        return;
    }
    if (tgd_whole(prev, why, sizeof why)) snprintf(i->previous, sizeof i->previous, "%s", prev);
    else tgc_log('W', "tgd", "rescue: %s is not whole (%s): not offered", prev, why);
#endif
}

void rescue_describe(rescue_info *i, const char *why) {
    char p[TGC_PATH_MAX], line[700];
    memset(i, 0, sizeof *i);
    i->why = why;
    i->held = !strcmp(why, RESCUE_WHY_BACK) && fast_held();
    find_previous(i);
    i->modules = modules_stored();
    cut_here("rescue-described");
    statef(p, sizeof p, TG_FILE_LAST_CRASH);
    const char *s = !strcmp(why, RESCUE_WHY_FAILED) && tgc_read(p, line, sizeof line) > 0 ? strstr(line, "suspect=") : NULL;
    if (!s) return;
    snprintf(i->suspect, sizeof i->suspect, "%.*s", (int)strcspn(s + 8, "; \n"), s + 8);
    if (!strcmp(i->suspect, "unknown") || !tgc_valid_token(i->suspect, sizeof i->suspect - 1)) i->suspect[0] = 0;
}

/* Home's recorder writes down what it changes of DJI's for a recording (mods/home/preload/rec_owed.h) and
 * gives it back from inside the UI. Of an earlier boot it means nothing: a restart gives back all of it. */
int rescue_owed(void) {
    char p[TGC_PATH_MAX], text[480], now[64];
    PJ(p, TG_PATH_DATA, "home/recorder.owed");
    if (tgc_read(p, text, sizeof text) <= 0 || strncmp(text, "boot=", 5)) return 0;
    tgc_boot_id(now, sizeof now);
    now[strcspn(now, "\n")] = 0;
    text[strcspn(text, "\n")] = 0;
    return now[0] && !strcmp(text + 5, now);
}

/* ---- the session ------------------------------------------------------------ */

typedef struct {
    const char *real;
    int expected, rehearse;
    pid_t ui, menu, rollback;
    int fd;                      /* the menu's reports, -1 before it runs */
    int64_t ui_at, beat_at, rollback_at;
    int shown, pressed, healthy, answered;
    char choice;
    const char *to;              /* where a rollback goes */
    char why[400];               /* what went wrong */
} rescue;

/* A rehearsal leaves state/ alone. */
static int answered(const rescue *r) { return r->rehearse ? 0 : rescue_clear(); }
static void note(const rescue *r, const char *what) { if (!r->rehearse) set_last_boot(what); }

static int start_menu(rescue *r, const rescue_info *info) {
    int fds[2];
    char path[PATH_MAX];
    snprintf(path, sizeof path, "%s/%s", r->real, TG_FILE_RESCUE);
    if (pipe2(fds, O_CLOEXEC) < 0) return -1;
    fcntl(fds[0], F_SETFL, O_NONBLOCK);
    char *argv[12] = { "tinkerglass_rescue", "--why", (char *)info->why };
    int n = 3;
    if (info->previous[0]) { argv[n++] = info->proven ? "--previous" : "--earlier"; argv[n++] = (char *)info->previous; }
    if (info->suspect[0]) { argv[n++] = "--suspect"; argv[n++] = (char *)info->suspect; }
    if (info->held) { argv[n++] = "--held"; argv[n++] = "1"; }
    if (info->modules) { argv[n++] = "--modules"; argv[n++] = "1"; }
    r->menu = fork();
    if (r->menu == 0) {
        signal(SIGTERM, SIG_DFL);
        unsetenv("LD_PRELOAD");
        int nul = open("/dev/null", O_RDWR);
        if (nul >= 0) { dup2(nul, 0); dup2(nul, 1); dup2(nul, 2); }
        /* dup2 drops close-on-exec; on itself it does not */
        if (fds[1] == RESCUE_FD) fcntl(RESCUE_FD, F_SETFD, 0);
        else dup2(fds[1], RESCUE_FD);
        execv(path, argv);
        _exit(127);
    }
    close(fds[1]);
    if (r->menu < 0) { close(fds[0]); return -1; }
    r->fd = fds[0];
    r->beat_at = tgc_mono_ms();
    tgc_log('I', "tgd", "rescue: menu started (pid %d)", (int)r->menu);
    cut_here("rescue-menu");
    return 0;
}

/* The menu's reports so far. 0, or -1 when it is gone. */
static int read_menu(rescue *r, const rescue_info *info) {
    char b[64];
    ssize_t n;
    while ((n = read(r->fd, b, sizeof b)) > 0) {
        r->beat_at = tgc_mono_ms();
        for (ssize_t i = 0; i < n; i++) {
            if (b[i] == RESCUE_SHOWN) { r->shown = 1; cut_here("rescue-shown"); }
            else if (b[i] == RESCUE_PRESSED) r->pressed = 1;
            else if (b[i] == RESCUE_PREVIOUS && !info->previous[0]) tgc_log('W', "tgd", "rescue: there is no earlier version");
            else if (b[i] != RESCUE_ALIVE && !r->choice && strchr("avdxb", b[i])) r->choice = b[i];
        }
    }
    return n == 0 || (errno != EAGAIN && errno != EINTR) ? -1 : 0;
}

/* One look at everything that must hold. 0, or -1 with r->why. */
static int watch(rescue *r, const rescue_info *info) {
    int status;
    char report[300];
    if (waitpid(r->ui, &status, WNOHANG) == r->ui) {
        char how[64];
        describe(status, how, sizeof how);
        r->ui = 0;
        if (!r->rehearse) record_crash(how);
        snprintf(r->why, sizeof r->why, "dji_glasses %s", how);
        return -1;
    }
    int64_t now = tgc_mono_ms();
    int up = is_healthy(r->ui, r->expected, report, sizeof report);
    if (r->fd < 0 && up && start_menu(r, info) < 0) {
        snprintf(r->why, sizeof r->why, "cannot start the menu: %s", strerror(errno));
        return -1;
    }
    /* a choice made just before the menu ended still counts */
    if (r->fd >= 0 && read_menu(r, info) < 0 && !r->choice) {
        snprintf(r->why, sizeof r->why, "the menu ended");
        return -1;
    }
    if (!r->healthy && now - r->ui_at >= HEALTH_CHECK_MS) {
        if (!up || !r->shown) {
            snprintf(r->why, sizeof r->why, "%s%s", up ? "the menu did not show" : "not healthy: ", up ? "" : report);
            return -1;
        }
        r->healthy = 1;
        tgc_log('I', "tgd", "rescue: running (%s)", report);
    }
    if (r->shown && !r->choice && now - r->beat_at > STALL_MS) {
        snprintf(r->why, sizeof r->why, "the menu hangs");
        return -1;
    }
    if (r->healthy && r->pressed && !r->answered) {
        r->answered = 1;
        answered(r);             /* if it cannot be written the count stays: DJI's UI next time */
    }
    return 0;
}

static void end_menu(rescue *r) {
    kill_child(r->menu, "the rescue menu");
    r->menu = 0;
    if (r->fd >= 0) close(r->fd);
    r->fd = -1;
}

static void end_ui(rescue *r) {
    end_menu(r);                 /* gives the screen back while the UI still runs */
    if (r->ui > 0 && !g_term) let_ui_settle(proc_age_ms(r->ui), "the rescue UI");
    kill_child(r->ui, "the rescue UI");
    r->ui = 0;
}

static void to_stock(rescue *r, const char *last_boot) {
    end_ui(r);
    restore_stock(last_boot);
    note(r, last_boot);
}

static int attempts_now(void) {
    char p[TGC_PATH_MAX];
    statef(p, sizeof p, TG_FILE_ATTEMPTS);
    long a = tgc_read_long(p, TG_LIMIT_BOOT_ATTEMPTS_MAX);
    return a < 0 || a > TG_LIMIT_BOOT_ATTEMPTS_MAX ? TG_LIMIT_BOOT_ATTEMPTS_MAX : (int)a;
}

static int fail(rescue *r) {
    char line[250];
    tgc_log('E', "tgd", "rescue: %s; DJI's UI", r->why);
    /* the next start is saved already (save_choice) */
    if (r->rollback > 0) tgc_log('W', "tgd", "rescue: going back to %s goes on by itself; it starts at the next power-on", r->to);
    snprintf(line, sizeof line, "rescue failed: %.200s", r->why);
    to_stock(r, line);
    /* nothing left to try by itself: as before rescue existed, until boot start is armed again */
    if (!r->rehearse && attempts_now() >= TG_LIMIT_BOOT_ATTEMPTS_MAX) boot_trigger_remove();
    return 1;
}

/* The state the next boot finds: one try, then rescue again; once another version is current
 * (`switched`) it starts afresh. The start count before rescue's: cut off anywhere, the next start is counted.
 * The modules' first of all: with only that saved, the next start does what was chosen, or is rescue again. */
static int save_choice(int switched, int alone) {
    int a = attempts_now(), left = TG_LIMIT_BOOT_ATTEMPTS_MAX - 1;
    if ((alone ? modules_alone() : modules_again()) < 0) return -1;
    cut_here("choice-modules");
    if (store_count(TG_FILE_ATTEMPTS, switched ? 0 : a < left ? a : left) < 0) return -1;
    cut_here("choice-attempts");
    if (rescue_clear() < 0) return -1;
    cut_here("choice-saved");
    return 0;
}

/* Restart; the menu stays on the screen meanwhile. DJI's UI if no restart comes. */
static int restart(rescue *r) {
    if (r->rehearse) {
        tgc_log('I', "tgd", "rescue: tried by hand: \"%s\" is not carried out", r->choice == RESCUE_AGAIN ? "Try again" : r->choice == RESCUE_ALONE ? "Start without modules" : "Go back");
        to_stock(r, "rescue: tried by hand");
        return 0;
    }
    if (save_choice(r->choice == RESCUE_PREVIOUS, r->choice == RESCUE_ALONE) < 0) {
        snprintf(r->why, sizeof r->why, "cannot save the choice");
        return fail(r);
    }
    set_last_boot(r->choice == RESCUE_AGAIN ? "rescue: try again" : r->choice == RESCUE_ALONE ? "rescue: without modules" : "rescue: earlier version");
    if (tgd_power_reboot() == 0)
        for (int64_t end = tgc_mono_ms() + REBOOT_MS; !g_term && tgc_mono_ms() < end;) tgc_sleep_ms(100);
    if (g_term) { end_menu(r); return 0; }      /* the UI takes the shutdown like DJI's own */
    end_ui(r);
    restore_stock("no restart came");
    return 0;
}

/* The choice is saved before anything is switched: whatever happens to this session, the next boot
 * has one try with what is current then, and rescue after that. -1 with r->why. */
static int start_rollback(rescue *r, const char *to) {
    if (save_choice(0, 0) < 0) {
        snprintf(r->why, sizeof r->why, "cannot save the choice");
        return -1;
    }
    tgc_log('I', "tgd", "rescue: going back to %s", to);
    r->to = to;
    r->rollback_at = tgc_mono_ms();
    r->rollback = fork();
    if (r->rollback < 0) snprintf(r->why, sizeof r->why, "cannot run tgd rollback");
    if (r->rollback) return r->rollback < 0 ? -1 : 0;
    signal(SIGHUP, SIG_IGN);
    signal(SIGTERM, SIG_IGN);    /* it may have /vendor writable: it always gets to finish */
    int nul = open("/dev/null", O_RDWR);
    if (nul >= 0) { dup2(nul, 0); dup2(nul, 1); dup2(nul, 2); }
    setsid();
    /* from and to by name: a host may have installed something since the menu was drawn */
    execl("/proc/self/exe", "tgd", "rollback-from", strrchr(r->real, '/') + 1, to, (char *)NULL);
    _exit(127);
}

/* 1 done, 0 still running, -1 failed or too slow (it is left to finish) */
static int poll_rollback(rescue *r) {
    int st;
    if (waitpid(r->rollback, &st, WNOHANG) == r->rollback) {
        r->rollback = 0;
        /* 3: swapped, but not cleanly (install.c rollback_result); the restart mounts /vendor read-only */
        if (WIFEXITED(st) && (WEXITSTATUS(st) == 0 || WEXITSTATUS(st) == 3)) return 1;
        snprintf(r->why, sizeof r->why, "cannot go back to the earlier version (see the log)");
        return -1;
    }
    if (tgc_mono_ms() - r->rollback_at < ROLLBACK_MS) return 0;
    snprintf(r->why, sizeof r->why, "going back to the earlier version takes too long");
    return -1;
}

/* A host installed a version meanwhile: its tgd takes over with a normal session. Only returns when
 * that failed (1) or has to wait (0). */
static int hand_over(rescue *r) {
    char p[TGC_PATH_MAX], cur[TGC_PATH_MAX], next[PATH_MAX], dir[PATH_MAX];
    int lock = tgd_lock_vendor(LOCK_SH | LOCK_NB);
    if (lock < 0) return 0;
    runf(p, sizeof p, TG_FILE_SWITCH_REQ);
    unlink(p);
    P(cur, TG_PATH_CURRENT);
    int ok = realpath(cur, dir) != NULL;
    close(lock);
    if (!ok || snprintf(next, sizeof next, "%s/%s", dir, TG_FILE_TGD) >= (int)sizeof next || access(next, X_OK) < 0) {
        tgc_log('E', "tgd", "rescue: switch: the installed version cannot run; staying in rescue");
        return 0;
    }
    tgc_log('I', "tgd", "rescue: handing over to %s", strrchr(dir, '/') + 1);
    end_ui(r);
    if (!r->rehearse) store_count(TG_FILE_ATTEMPTS, 0);
    answered(r);
    note(r, "rescue: updated from a host");
    hold_hangup(1);
    execl(next, "tgd", "start", "--handover", (char *)NULL);
    tgc_log('E', "tgd", "rescue: cannot run the new tgd: %s", strerror(errno));
    restore_stock("cannot run the new tgd");
    return 1;
}

/* A host, or init, ends or replaces this session. 1: it is over, with *rc. */
static int outside(rescue *r, int *rc) {
    char p[TGC_PATH_MAX];
    int power = take_power_request();
    runf(p, sizeof p, TG_FILE_STOP_REQ);
    if (power || stop_requested()) {
        unlink(p);
        *rc = 0;
        if (!g_term) answered(r);                /* someone is in control */
        if (power && (power == POWER_OFF ? tgd_power_off() : tgd_power_reboot()) == 0) {
            end_menu(r);
            return 1;
        }
        to_stock(r, g_term ? "rescue: ended with the goggles" : "rescue: stopped from a host");
        return 1;
    }
    runf(p, sizeof p, TG_FILE_RELOAD_REQ);
    unlink(p);
    runf(p, sizeof p, TG_FILE_SWITCH_REQ);
    if (tgc_exists(p) && !r->rollback && hand_over(r)) { *rc = 1; return 1; }
    return 0;
}

int rescue_run(const char *preload, int expected, const char *real, const rescue_info *info) {
    rescue r = { .real = real, .expected = expected, .rehearse = info->rehearse, .fd = -1 };
    int rc = 0;
    cut_here("rescue-stock-stopped");
    r.ui = spawn_ui(preload, expected);
    r.ui_at = tgc_mono_ms();
    if (r.ui < 0) {
        snprintf(r.why, sizeof r.why, "cannot start dji_glasses: %s", strerror(errno));
        return fail(&r);
    }
    tgc_log('W', "tgd", "rescue: dji_glasses with core.display only (%s%s)", info->why, info->rehearse ? ", tried by hand" : "");
    write_session("rescue", r.ui, 0, real, 1);
    note(&r, "rescue");
    cut_here("rescue-ui");
    for (;;) {
        tgc_sleep_ms(100);
        reap_left();
        if (outside(&r, &rc)) return rc;
        if (watch(&r, info) < 0) return fail(&r);
        if (r.rollback) {
            int done = poll_rollback(&r);
            if (done < 0) return fail(&r);
            if (done) { cut_here("rolled-back"); return restart(&r); }
            continue;
        }
        switch (r.choice) {
        case RESCUE_AGAIN:
        case RESCUE_ALONE:
            return restart(&r);
        case RESCUE_PREVIOUS:
            if (r.rehearse) return restart(&r);
            if (start_rollback(&r, info->previous) < 0) return fail(&r);
            break;
        case RESCUE_DJI:
            answered(&r);
            to_stock(&r, "rescue: DJI mode");
            return 0;
        case RESCUE_LEAVE:       /* for this power-on, as the menu says: the next one is not paused */
            answered(&r);
            to_stock(&r, "rescue: left with Back");
            return 0;
        default:
            break;
        }
    }
}

/* ---- a word over DJI's UI --------------------------------------------------- */

#ifdef TG_HOST
#define WORD_MS tmo("TG_TEST_WORD_MS", 40000)
#define WORD_UI_MS tmo("TG_TEST_HEALTH_MS", 15000)
#else
#define WORD_MS 40000L         /* the program goes by itself after 30 s */
/* A UI that has not drawn by then hangs: its first picture came 6 to 7 s after its start (four saved starts), and the loader
 * reports it within a second. Sooner would gain nothing: no UI is stopped before it is as old as this (ui_settle_s) */
#define WORD_UI_MS (TG_LIMIT_UI_SETTLE_S * 1000L)
#endif

void rescue_word(pid_t ui, int64_t since, int expected, const char *real) {
    const rescue_info info = { .why = RESCUE_WHY_OWED, .rehearse = 1 };
    rescue r = { .real = real, .expected = expected, .rehearse = 1, .ui = ui, .ui_at = since, .fd = -1 };
    int rc, status, said = 0;
    int64_t menu_at = 0;
    char report[300];
    write_session("rescue", ui, 0, real, 1);
    for (;;) {
        tgc_sleep_ms(100);
        reap_left();
        if (outside(&r, &rc)) return;
        int64_t now = tgc_mono_ms();
        if (waitpid(r.ui, &status, WNOHANG) == r.ui) {
            r.ui = 0;
            restore_stock("the UI with the word ended");      /* first: the program may take its time to end */
            end_menu(&r);
            return;
        }
        if (!r.healthy) {
            r.healthy = ui_draws(r.ui, expected, report, sizeof report);
            if (r.healthy) said = start_menu(&r, &info) < 0;
            else if (now - r.ui_at >= WORD_UI_MS) {
                tgc_log('E', "tgd", "DJI's UI with core.display does not draw (%s)", report);
                end_ui(&r);
                restore_stock("not healthy");
                return;
            }
            menu_at = now;
            continue;
        }
        if (!said && (read_menu(&r, &info) < 0 || r.choice || now - r.beat_at > STALL_MS || now - menu_at > WORD_MS)) {
            tgc_log(r.shown ? 'I' : 'E', "tgd", r.shown ? "it was said" : "it could not be said");
            end_menu(&r);
            said = 1;
        }
    }
}

void module_word(const char *real, const char *part, const char *why, int instead) {
    char p[TGC_PATH_MAX], want[256], path[PATH_MAX];
    runf(p, sizeof p, TG_FILE_RADIO_WANT);
    if (tgc_read(p, want, sizeof want) > 0 && !strstr(want, "source=none\n")) return;    /* over a picture nobody needs it */
    snprintf(path, sizeof path, "%s/%s", real, TG_FILE_RESCUE);
    pid_t pid = fork();
    if (pid < 0) tgc_log('W', "tgd", "module %s: it could not be said: %s", part, strerror(errno));
    if (pid) { if (pid > 0) left_running(pid); return; }
    signal(SIGTERM, SIG_DFL);
    unsetenv("LD_PRELOAD");
    int nul = open("/dev/null", O_RDWR);        /* nobody waits for its reports */
    if (nul < 0) _exit(127);
    for (int fd = 0; fd <= RESCUE_FD; fd++) if (fd != nul) dup2(nul, fd);
    fcntl(RESCUE_FD, F_SETFD, 0);
    execl(path, "tinkerglass_rescue", "--why", RESCUE_WHY_MODULE, "--part", part, "--reason", why, "--instead", instead ? "1" : "0", (char *)NULL);
    _exit(127);
}
