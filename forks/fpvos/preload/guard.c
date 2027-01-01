/*
 * guard.c — what the session cannot do for itself:
 *
 *   an armed O4 aircraft   run/fpvos/flying exists while there is one, and the session does not take the radio
 *   a session was killed   run/fpvos/radio without its lock: starts `fpvos_view stock`, which puts DJI's firmware back
 *   a session hangs        ended when the User wants DJI's radio back (fpvos_unhang.h)
 *
 *   DJI's UI               told whether a session runs (stock_osd.c, record.c)
 *   DJI's camera view      opens only once the receiver has given the plane (camera_view.c)
 *
 * After entry.c of the Analog mod and of OpenOFDM.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "camera_guard.h"
#include "fpvos_by_home.h"
#include "fpvos_paths.h"
#include "fpvos_session.h"
#include "osd.h"
#include "tg_fpvos_contract.h"
#include "tg_status.h"
#include "fpvos_left_behind.h"
#include "fpvos_unhang.h"

#define ROUND_MS     250
#define RETRY_ROUNDS 120 /* 30 s: a restore takes up to about 25 s */
#define TRIES        3
#define HANGS_ROUNDS (20000 / ROUND_MS) /* also while the radio is loaded: a single wait for its USB takes up to 15 s */
#define DEAD_ROUNDS  (16000 / ROUND_MS) /* a receiver without its session, and not one of its threads runs: longer than that wait, it may be putting DJI's
                                         * firmware back */
#define WAKES_ROUNDS (2000 / ROUND_MS)  /* from SIGTERM to SIGKILL */
#define OPEN_ROUNDS  40  /* 10 s for DJI's UI to start telling; then warn that arming is not seen */

static const tg_host *H;
static char g_run[200], g_root[208], g_bin[300], g_lock[256]; /* g_run: fpvOS' own, g_root: that of all */

static int file(char *out, size_t cap, const char *name) {
    const int n = snprintf(out, cap, "%s/%s", g_run, name);
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

static int read_text(const char *path, char *out, size_t cap) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t n = read(fd, out, cap - 1);
    close(fd);
    out[n > 0 ? n : 0] = 0;
    return n > 0 ? 0 : -1;
}

static int session_runs(void) { return fpvos_session_held(g_lock); }

/* As the menu starts a program: not our child, in its own session, without our preloads. Only exec-safe calls after
 * the fork: this process has many threads. */
static void run_stock(void) {
    extern char **environ;
    static char *env[256];
    int n = 0;
    for (int i = 0; environ[i] && n < 255; i++)
        if (strncmp(environ[i], "LD_PRELOAD=", 11)) env[n++] = environ[i];
    env[n] = NULL;
    char *argv[] = { g_bin, (char *)"stock", NULL };
    const pid_t pid = fork();
    if (pid == 0) {
        if (fork() != 0) _exit(0);
        setsid();
        const int nul = open("/dev/null", O_RDWR);
        if (nul >= 0) { dup2(nul, 0); dup2(nul, 1); dup2(nul, 2); }
        for (int fd = 3; fd < 1024; fd++) close(fd); /* the UI's devices */
        execve(g_bin, argv, env);
        _exit(127);
    }
    if (pid > 0) waitpid(pid, NULL, 0);
}

/* A session was killed. 1: the radio is kept, somebody may start another one. A home screen that decides says itself what is wanted: only a whole request
 * for another receiver, or for none, gives the radio back at once. Else it has as long as with the other receivers, also while it is away. `asked`: its
 * last whole request. Without one: who says "again" in run/fpvos/front (fpvos_front.h) */
#define BY_HOME_KEEP_MS 45000 /* longer than that home screen waits for a start */
static int kept(const fpvos_front *other, int asked, int64_t *since, int64_t now_ms) {
    if (!fpvos_by_home()) return fpvos_front_keeps(other, since, now_ms);
    if (asked == FPVOS_ASKED_OTHER || asked == FPVOS_ASKED_LOOK) return 0;
    if (!*since) *since = now_ms;
    return now_ms - *since < BY_HOME_KEEP_MS;
}

static void restore_step(const char *radio, const char *lock, const fpvos_front *other) {
    static int wait, tries, flew, asked = FPVOS_ASKED_NOT_WHOLE;
    static int64_t since;
    static struct timespec of; /* the session's note that `wait`, `tries` and `flew` are for */
    struct timespec t;
    struct stat st;
    char boot[64];
    if (stat(radio, &st) != 0) { wait = tries = flew = 0; since = 0; return; }
    if (st.st_mtim.tv_sec != of.tv_sec || st.st_mtim.tv_nsec != of.tv_nsec) { /* of a new session: it has tries of its own, at once */
        of = st.st_mtim;
        wait = tries = flew = 0;
    }
    if (fpvos_by_home()) { /* also while a session runs: after a crash it may not be there to read */
        const int now = fpvos_home_asks(g_root);
        if (now != FPVOS_ASKED_NOT_WHOLE) asked = now;
    }
    if (wait > 0) { wait--; return; }
    if (fpvos_lock_held(lock)) { since = 0; return; }
    if (read_text("/proc/sys/kernel/random/boot_id", boot, sizeof boot) != 0) return;
    const int holds = fpvos_note_holds(radio, boot);
    if (holds < 0) return;
    if (!holds) { /* the goggles were restarted since, and with them the radio */
        (void)unlink(radio);
        return;
    }
    if (tries >= TRIES) return;
    /* An aircraft on DJI's link is armed: `stock` would refuse, and with the tries used up DJI's firmware would stay away after the landing. That ends by
     * itself 10 s after the last word of that aircraft (stock_osd.c). Then it is given back at once, whoever Home asks for: that aircraft needs it */
    if (stock_osd_flying()) { flew = 1; return; }
    clock_gettime(CLOCK_MONOTONIC, &t);
    if (!tries && !flew && kept(other, asked, &since, (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000)) return;
    if (++tries == TRIES) TG_LOG(H, TG_ERROR, "last try to put DJI's radio firmware back; if O4 stays away restart the goggles");
    else TG_LOG(H, TG_WARN, "a session was killed: putting DJI's radio firmware back");
    run_stock();
    wait = RETRY_ROUNDS;
}

static int told_to_leave(const char *leave) {
    if (!fpvos_by_home()) return access(leave, F_OK) == 0; /* a session that runs takes it away at once */
    const int asked = fpvos_home_asks(g_root);
    return asked == FPVOS_ASKED_OTHER || asked == FPVOS_ASKED_LOOK;
}

static void unhang(fpvos_hang *h, const fpvos_who *who, int hangs, int dead, const char *name) {
    static const char *const did[] = { "", "told to end", "killed", "it cannot be ended, only off and on helps" };
    const int step = fpvos_unhang_step(h, who, hangs, dead, WAKES_ROUNDS);
    if (step) TG_LOG(H, step == FPVOS_UNHANG_STAYS ? TG_ERROR : TG_WARN, "%s hangs: %s", name, did[step]);
}

/* The User wants DJI's radio back, and the session hangs: it is ended, never unasked, for the picture may go on meanwhile. Its receiver ends by itself
 * then, or is ended here: at once if not one of its threads runs, for then there is no picture either. While the session runs that one is the session's
 * (child_wait()). Nothing of this while an aircraft on DJI's link is armed. Afterwards restore_step() goes on */
static void unhang_step(int on, const char *lock, const char *leave) {
    static fpvos_hang of_session, of_receiver;
    static const fpvos_who nobody;
    fpvos_who session = nobody, receiver = nobody;
    fpvos_stat s;
    if (on) (void)fpvos_who_read(lock, &session, &receiver);
    const int may = !stock_osd_flying(), hangs = may && told_to_leave(leave) ? HANGS_ROUNDS : 0;
    const int alone = !fpvos_who_is(&session, &s);
    unhang(&of_session, &session, hangs, 0, "the session");
    unhang(&of_receiver, alone ? &receiver : &nobody, hangs, may ? DEAD_ROUNDS : 0, "the receiver of a session that is gone");
}

static void flying_step(const char *path) {
    static int was;
    const int now = stock_osd_flying();
    if (now == was) return;
    if (now) {
        const int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
        if (fd < 0) return; /* again in the next round */
        close(fd);
    } else {
        (void)unlink(path);
    }
    was = now;
}

/* That fpvos_session_held() is known here */
static void listener_say(const char *path) {
    char boot[64], next[264];
    if (read_text("/proc/sys/kernel/random/boot_id", boot, sizeof boot) != 0) return;
    boot[strcspn(boot, "\n")] = 0;
    snprintf(next, sizeof next, "%s.tmp", path);
    FILE *f = fopen(next, "we");
    const int whole = f && fprintf(f, "boot=%s\npid=%d\n", boot, (int)getpid()) > 0;
    if ((f && fclose(f) != 0) || !whole || rename(next, path) != 0) TG_LOG(H, TG_WARN, "%s cannot be written", path);
}

static void *guard_thread(void *arg) {
    (void)arg;
    char radio[256], lock[256], flying[256], status[256], front[256], leave[256];
    if (file(radio, sizeof radio, TG_FPVOS_RADIO_FILE) || file(lock, sizeof lock, TG_FPVOS_LOCK_FILE) ||
        file(flying, sizeof flying, TG_FPVOS_FLYING_FILE) || file(status, sizeof status, TG_HOME_STATUS) ||
        file(front, sizeof front, TG_FPVOS_FRONT_FILE) || file(leave, sizeof leave, TG_FPVOS_LEAVE_FILE)) return NULL;
    (void)unlink(flying);
    if (!fpvos_lock_held(lock)) (void)unlink(status); /* why an earlier session failed */
    char listener[256];
    if (!file(listener, sizeof listener, TG_FPVOS_LISTENER_FILE)) listener_say(listener);
    int ui = 0, blind = 0, told = 0;
    for (;;) {
        /* The OSD and the recorder can be off for a goggles (TG_OSD_UI_ENABLED). The look for an armed aircraft
         * needs only functions by name and runs without them, as does the restore below. */
        if (!ui && stock_osd_start(H) == 0) {
            ui = 1;
            if (TG_OSD_UI_ENABLED) record_start(H);
        }
        if (!ui && blind < OPEN_ROUNDS && ++blind == OPEN_ROUNDS)
            TG_LOG(H, TG_WARN, "DJI's UI does not tell: an armed O4 aircraft will not stop a session");
        const int on = fpvos_session_held(lock);
        char said[512];
        stock_osd_battery(on && read_text(status, said, sizeof said) == 0 && strstr(said, "\n" TG_FPVOS_HUD_BATTERY_LINE "\n") != NULL);
        const fpvos_front asks = fpvos_front_read(front), other = on ? asks : (fpvos_front){ 0 };
        stock_osd_front(&other);
        record_front(other.recorder);
        stock_osd_session(on);
        if (ui) stock_osd_watch();
        if (ui && TG_OSD_UI_ENABLED) {
            record_step(on);
        }
        camera_view_step();
        const int refused = on && camera_view_refused();
        if (refused && !told) stock_osd_say(STOCK_OSD_SAY_CAMERA, 0);
        told = refused;
        flying_step(flying);
        unhang_step(on, lock, leave);
        restore_step(radio, lock, &asks);
        usleep(ROUND_MS * 1000);
    }
    return NULL;
}

void guard_start(const tg_host *host) {
    H = host;
    char files[200];
    pthread_t t;
    if (H->path(TG_PATH_KIND_RUN, NULL, g_run, sizeof g_run) <= 0 ||
        H->path(TG_PATH_KIND_FILES, NULL, files, sizeof files) <= 0) return;
    snprintf(g_root, sizeof g_root, "%s/..", g_run);
    (void)fpvos_view_bin(g_bin, sizeof g_bin, files);
    if (!file(g_lock, sizeof g_lock, TG_FPVOS_LOCK_FILE)) camera_view_start(H, g_run, session_runs);
    if (pthread_create(&t, NULL, guard_thread, NULL) == 0) pthread_detach(t);
    else TG_LOG(H, TG_ERROR, "no guard: a killed session would keep the radio until a restart");
}
