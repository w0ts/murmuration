/*
 * The core processes under tgd: the hub (core.hub), the link (core.link) and the core that runs
 * the services (TG_FILE_CORE). Each is started with the session, restarted with a backoff when it dies, and stopped at the end of the session.
 *
 * Nothing here may delay or endanger the UI: they start after dji_glasses was spawned, a start
 * is one fork/exec, deaths are noticed with WNOHANG in the session loop and never count as a UI
 * crash, and the health check and the boot attempt ladder don't look at them. A version without one of them in its index simply runs without it.
 *
 * At the end of the session tgd sends SIGTERM first (the hub stops the hardware it shares,
 * TG_LIMIT_HUB_STOP_MS at most), stops the UI meanwhile, then waits, kills what is left (one that
 * not even that ends is given up on, session.h) and,
 * if the IMU marker says a start was never followed by a confirmed stop (the hub and its
 * helper both died), runs the hub's stopper once (TG_LIMIT_HUB_STOPPER_MS at most). The core stops
 * its services itself in that time; session.c stop_services does it when the core had to be killed.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include "session.h"
#include "tg_oom.h"

#ifdef TG_HOST
static long core_tmo(const char *env, long dflt) {
    const char *v = getenv(env);
    return v ? atol(v) : dflt;
}
#define RESTART_MIN_MS core_tmo("TG_TEST_HUB_RESTART_MS", TG_LIMIT_HUB_RESTART_MIN_MS)
#define STOP_MS core_tmo("TG_TEST_HUB_STOP_MS", TG_LIMIT_HUB_STOP_MS)
#else
#define RESTART_MIN_MS TG_LIMIT_HUB_RESTART_MIN_MS
#define STOP_MS TG_LIMIT_HUB_STOP_MS
#endif

static void core_setup(tgd_core *c, const char *name, const char *file, int imu_stopper, int pass_dir, int oom,
                       const char *version_dir, const idx_t *x) {
    memset(c, 0, sizeof *c);
    c->name = name;
    c->imu_stopper = imu_stopper;
    c->oom = oom;
    const char *base = strrchr(file, '/');
#ifdef TG_FLAT
    /* a program lies in /vendor by its name (host/core/src/flat.ts, flatBinName) */
    char flat[TGC_PATH_MAX];
    snprintf(flat, sizeof flat, TG_FLAT_PREFIX "%s", base ? base + 1 : file);
    c->enabled = idx_find(x, flat) != NULL;
    tgc_path(c->path, sizeof c->path, flat);
#else
    const int of_module = modules_path(file, c->path, sizeof c->path);
    c->enabled = of_module || idx_find(x, file) != NULL;
    /* from the resolved version dir, like LD_PRELOAD: an install during the session doesn't
     * change what a restart runs */
    if (!of_module) snprintf(c->path, sizeof c->path, "%s/%s", version_dir, file);
#endif
    if (pass_dir) snprintf(c->arg, sizeof c->arg, "%s", version_dir);
    snprintf(c->argv0, sizeof c->argv0, "%s", base ? base + 1 : file);
    c->backoff_ms = RESTART_MIN_MS;
}

void cores_setup(tgd_cores *s, const char *version_dir, const idx_t *x) {
    core_setup(&s->c[0], "hub", TG_FILE_HUB, 1, 0, TG_OOM_CORE, version_dir, x);
    /* the link reads the version's menu file (the apps it may start). Its score stays: it starts tgd, tgd starts DJI's UI,
     * and they would begin with it */
    core_setup(&s->c[1], "link", TG_FILE_LINK, 0, 1, 0, version_dir, x);
#ifdef TG_FLAT
    s->c[1].enabled = 0;     /* it serves the link interfaces of our USB mode, which the N3 does not have */
#endif
    core_setup(&s->c[2], "core", TG_FILE_CORE, 0, 0, TG_OOM_CORE, version_dir, x);
    if (s->c[2].enabled) radioback_core(s->c[2].path);
}

/* oom: when it ends if memory runs out (tg_oom.h), 0: as tgd itself */
static pid_t spawn(const char *path, const char *argv0, const char *arg, int oom) {
    pid_t pid = fork();
    if (pid != 0) return pid;
    signal(SIGTERM, SIG_DFL);
    signal(SIGPIPE, SIG_DFL);
    unsetenv("LD_PRELOAD");
    const int raised = oom ? tg_oom_set(oom) : 0;
    if (raised < 0) tgc_log('W', "tgd", "%s: its place when memory runs out is not set: %s", argv0, strerror(-raised));
    /* never on tgd's stdout: that is the JSON channel of a foreground `tgd start` */
    int nul = open("/dev/null", O_RDWR);
    if (nul >= 0) { dup2(nul, 0); dup2(nul, 1); dup2(nul, 2); if (nul > 2) close(nul); }
    execl(path, argv0, arg && *arg ? arg : (char *)NULL, (char *)NULL);
    _exit(127);
}

static void core_poll(tgd_core *c) {
    if (!c->enabled) return;
    int64_t now = tgc_mono_ms();
    if (c->pid > 0) {
        int st;
        if (waitpid(c->pid, &st, WNOHANG) != c->pid) return;
        long ran = (long)(now - c->started);
        char why[64];
        if (WIFSIGNALED(st)) snprintf(why, sizeof why, "killed by signal %d", WTERMSIG(st));
        else snprintf(why, sizeof why, "exited with %d", WIFEXITED(st) ? WEXITSTATUS(st) : -1);
        /* one that ran a while starts over at the short delay; one that keeps dying waits
         * longer each time, up to TG_LIMIT_HUB_RESTART_MAX_MS */
        if (ran >= TG_LIMIT_HUB_RESTART_MAX_MS) c->backoff_ms = RESTART_MIN_MS;
        c->next = now + c->backoff_ms;
        tgc_log('W', "tgd", "%s %s after %ld ms; restarting in %ld ms", c->name, why, ran, c->backoff_ms);
        c->backoff_ms = c->backoff_ms * 2 > TG_LIMIT_HUB_RESTART_MAX_MS ? TG_LIMIT_HUB_RESTART_MAX_MS : c->backoff_ms * 2;
        c->pid = 0;
        return;
    }
    if (now < c->next) return;
    c->pid = spawn(c->path, c->argv0, c->arg, c->oom);
    if (c->pid < 0) {
        tgc_log('E', "tgd", "%s: fork failed: %s", c->name, strerror(errno));
        c->pid = 0;
        c->next = now + c->backoff_ms;
        return;
    }
    c->started = now;
    tgc_log('I', "tgd", "%s started (pid %d)", c->name, (int)c->pid);
}

static void core_term(tgd_core *c) {
    if (!c->enabled) return;
    c->enabled = 0;                            /* no restarts from here on */
    if (c->pid > 0) {
        kill(c->pid, SIGTERM);
        c->term_at = tgc_mono_ms();
    }
}

/* Wait for pid until deadline (monotonic ms), then SIGKILL. 1 if it had to be killed: collect_by. */
static int killed_by(pid_t pid, int64_t deadline) {
    while (waitpid(pid, NULL, WNOHANG) == 0) {
        if (tgc_mono_ms() >= deadline) { kill(pid, SIGKILL); return 1; }
        tgc_sleep_ms(50);
    }
    return 0;
}

static void stop_imu(tgd_core *c) {
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_HUB_IMU_ON);
    if (!tgc_exists(p) || !tgc_exists(c->path)) return;
    tgc_log('W', "tgd", "the hub left the MCU attitude stream marked on: running its stopper");
    pid_t s = spawn(c->path, c->argv0, "-Z", 0);
    if (s < 0) return;
    if (!killed_by(s, tgc_mono_ms() + TG_LIMIT_HUB_STOPPER_MS)) return;
    tgc_log('E', "tgd", "hub stopper hung, killed");
    collect_by(s, "the hub's stopper", kill_deadline());
}

void cores_poll(tgd_cores *s) {
    for (int i = 0; i < TGD_CORES; i++) core_poll(&s->c[i]);
}

void cores_term_starters(tgd_cores *s) { core_term(&s->c[1]); core_term(&s->c[2]); }

/* The link first: it may be starting an app through the menu, which is about to stop. */
void cores_term(tgd_cores *s) {
    for (int i = TGD_CORES - 1; i >= 0; i--) core_term(&s->c[i]);
}

/* All of them wait at the same time, before and after SIGKILL. */
int cores_finish(tgd_cores *s) {
    int killed[TGD_CORES] = {0};
    cores_term(s);
    for (int i = TGD_CORES - 1; i >= 0; i--) {
        tgd_core *c = &s->c[i];
        if (c->pid <= 0) continue;
        killed[i] = killed_by(c->pid, c->term_at + STOP_MS);
        if (killed[i]) tgc_log('E', "tgd", "%s did not stop in %ld ms, killed", c->name, (long)STOP_MS);
        else tgc_log('I', "tgd", "%s stopped", c->name);
    }
    int64_t deadline = kill_deadline();
    for (int i = TGD_CORES - 1; i >= 0; i--) {
        tgd_core *c = &s->c[i];
        if (killed[i]) collect_by(c->pid, c->name, deadline);
        c->pid = 0;
        if (c->imu_stopper) stop_imu(c);
    }
    return killed[2];
}

int cores_is_core(const char *base) {
    static const char *const files[] = { "/" TG_FILE_HUB, "/" TG_FILE_LINK, "/" TG_FILE_CORE, "/" TG_FILE_CORE_PLUGINS };
    for (size_t i = 0; i < sizeof files / sizeof *files; i++) if (!strcmp(base, strrchr(files[i], '/') + 1)) return 1;
    return 0;
}
