/*
 * guard.c — what the session cannot do for itself:
 *
 *   an armed O4 aircraft   run/fpvos/flying exists while there is one, and the session does not take the radio
 *   a session was killed   run/fpvos/radio without its lock: starts `fpvos_view stock`, which puts DJI's firmware back
 *
 *   the home screen        starts and ends the session where it is installed (radio_obey.h); another channel is the
 *                          session's own business. What it was told of the picture goes with a killed one (fpvos_home.h)
 *
 *   DJI's UI               told whether a session runs (stock_osd.c, record.c); no camera view meanwhile (camera_view.c)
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
#include <time.h>
#include <unistd.h>

#include "camera_guard.h"
#include "fpvos_home.h"
#include "radio_listener.h"
#include "fpvos_session.h"
#include "radio_between.h"
#include "osd.h"
#include "radio_unhang.h"
#include "radio_pause.h"
#include "radio_rec.h"
#include "tg_fpvos_contract.h"
#include "tg_request.h"
#include "tg_status.h"

#define ROUND_MS     250
#define HUNG_ROUNDS  (5000 / ROUND_MS)  /* a receiver whose session was killed has not run for 5 s: it hangs */
#define LEFT_ROUNDS  (60000 / ROUND_MS) /* or it runs, and has not ended by itself: it puts DJI's firmware back meanwhile */
#define HUNG_ASK_MS  900
#define HUNG_KILL_MS 2000
#define RETRY_ROUNDS 120 /* 30 s: a restore takes up to about 25 s */
#define TRIES        3

static const tg_host *H;
static char g_run[200], g_bin[300];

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

static int64_t now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* A session was killed, and its receiver hangs: that one has the lock too, and nobody left to end it. After this it is a crash
 * like any other (restore_step(), and the home screen). While the session lives, that ends it itself (child_wait()) */
static void hung_step(int on) {
    static radio_hung h;
    static int left;
    char path[256];
    const long pid = on && file(path, sizeof path, LEFTOVER_FILE) == 0 ? radio_noted(path) : 0;
    if (!pid || !radio_orphan(pid)) {
        h = (radio_hung){ .pid = 0 };
        left = 0;
        return;
    }
    if (radio_hung_rounds(&h, pid) < HUNG_ROUNDS && ++left < LEFT_ROUNDS) return;
    h = (radio_hung){ .pid = 0 };
    left = 0;
    if (leftover_end(path, HUNG_ASK_MS, HUNG_KILL_MS, NULL) == LEFTOVER_STAYS) TG_LOG(H, TG_ERROR, "the receiver of a killed session hangs and cannot be ended");
    else TG_LOG(H, TG_WARN, "the receiver of a killed session hung: ended");
}

static void unhang(radio_unhang *u, long pid, int may, const char *who) {
    const int did = radio_unhang_step(u, pid, may, RADIO_HANGS_MS, ROUND_MS, NULL);
    if (!did) return;
    TG_LOG(H, TG_ERROR, "%s hangs: %s", who, did == RADIO_UNHANG_ASKED ? "asked to end" : did == RADIO_UNHANG_KILLED ? "killed"
                                           : "it cannot be ended, only off and on helps");
    if (did == RADIO_UNHANG_ASKED && radio_unhang_say(FPVOS_HOME_ME, "fpvOS hung and was ended") != 0) TG_LOG(H, TG_WARN, "the home screen cannot be told");
}

/* The home screen wants the radio back, and the receiver or its session hangs: ended (radio_unhang.h). After its receiver the session puts
 * DJI's firmware back, after the session restore_step() does. A receiver without a session is hung_step()'s */
static void unhang_step(int on, const char *lock) {
    static radio_unhang session, receiver;
    char path[256];
    const long child = on && file(path, sizeof path, LEFTOVER_FILE) == 0 ? radio_noted(path) : 0;
    const int may = !radio_is_wanted(FPVOS_HOME_ME) && !stock_osd_flying();
    unhang(&receiver, child && !radio_orphan(child) ? child : 0, may, "the receiver");
    unhang(&session, on ? radio_unhang_holder(lock, "fpvos_view") : 0, may, "the session");
}

static void restore_step(const char *radio, const char *lock) {
    static radio_gap gap, between;
    static int wait, tries;
    static struct timespec of;
    char mark[64], boot[64];
    struct stat st;
    if (stat(radio, &st) != 0) { gap.since = between.since = wait = tries = 0; return; }
    if (st.st_mtim.tv_sec != of.tv_sec || st.st_mtim.tv_nsec != of.tv_nsec) { /* of a new session: it has tries of its own, at once */
        of = st.st_mtim;
        wait = tries = 0;
    }
    if (wait > 0) { wait--; return; }
    if (fpvos_lock_held(lock)) { gap.since = between.since = 0; return; }
    const int step = radio_between_step(&between, FPVOS_HOME_ME, stock_osd_flying(), now_ms());
    if (step == RADIO_BETWEEN_KEEP) return; /* another receiver of ours comes next */
    if (step == RADIO_BETWEEN_BACK) {
        TG_LOG(H, TG_WARN, "no other receiver took the radio: putting DJI's radio firmware back");
        run_stock();
        wait = RETRY_ROUNDS;
        return;
    }
    if (st.st_size == 0) { /* the battery came off before it was on flash: of an earlier start too */
        (void)unlink(radio);
        return;
    }
    if (read_text(radio, mark, sizeof mark) != 0 || read_text("/proc/sys/kernel/random/boot_id", boot, sizeof boot) != 0) return;
    if (strcmp(mark, boot) != 0) { /* the goggles were restarted since, and with them the radio */
        (void)unlink(radio);
        return;
    }
    if (tries >= TRIES) return;
    const radio_want w = radio_wanted_now();
    if (!radio_give_back(&gap, &w, FPVOS_HOME_ME, 0, 1, stock_osd_flying(), now_ms())) return; /* kept: the home screen asks once more */
    if (++tries == TRIES) TG_LOG(H, TG_ERROR, "last try to put DJI's radio firmware back; if O4 stays away restart the goggles");
    else TG_LOG(H, TG_WARN, "a session was killed: putting DJI's radio firmware back");
    run_stock();
    wait = RETRY_ROUNDS;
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

/* "CH 15" is saved as the last channel, then started as the menu does it. We transmit: only channels of the list.
 * A look for the paired air unit (radio_want.h) only listens, and leaves the last channel as it is: service/fpvos_look.c.
 * NULL, or why it does not start. */
static const char *want_start(const radio_want *w) {
    char data[200], conf[256], channel[16], path[TG_REQUEST_PATH];
    const int ch = fpvos_home_channel(w->channel), look = !strcmp(w->channel, RADIO_PROBE);
    static const char no_room[] = "The goggles' storage cannot be written";
    if (stock_osd_flying()) return "Not available: drone armed";
    if (ch < 0 && !look) return "fpvOS does not have this channel";
    static const char line[] = "fpvos --last\n";
    if (look) return tg_request_put(TG_PATH_RUN "/" TG_FILE_LAUNCH, "fpvos", line, sizeof line - 1, path, sizeof path) == 0 ? NULL : no_room;
    if (H->path(TG_PATH_KIND_DATA, NULL, data, sizeof data) <= 0) return no_room;
    snprintf(conf, sizeof conf, "%s/" TG_FPVOS_CONF_FILE, data);
    snprintf(channel, sizeof channel, "%d", ch);
    const char *const kv[][2] = { { "channel", channel } };
    if (radio_conf_set(conf, kv, 1) != 0) return no_room;
    return tg_request_put(TG_PATH_RUN "/" TG_FILE_LAUNCH, "fpvos", line, sizeof line - 1, path, sizeof path) == 0 ? NULL : no_room;
}

/* Record in the home screen's bar over the picture, where the home screen has no recorder of its own (recorder.h) */
static void home_record_step(int on) {
    static radio_rec r;
    if (radio_rec_step(&r, FPVOS_HOME_ME, on, record_runs())) record_toggle();
}

static void obey_step(int on) {
    static radio_obey o;
    const char *why;
    char leave[256];
    const radio_want w = radio_wanted_now();
    int fd;
    switch (radio_obey_step(&o, &w, FPVOS_HOME_ME, on, now_ms())) {
    case RADIO_DO_START:
        TG_LOG(H, TG_INFO, "the home screen chose fpvOS, %s", w.channel);
        if (!(why = want_start(&w))) break;
        TG_LOG(H, TG_WARN, "not started: %s", why);
        if (radio_why_say(FPVOS_HOME_ME, why) != 0) TG_LOG(H, TG_WARN, "the home screen cannot be told why");
        break;
    case RADIO_DO_STOP:
        TG_LOG(H, TG_INFO, "the home screen wants the radio back");
        fd = file(leave, sizeof leave, TG_FPVOS_LEAVE_FILE) == 0 ? open(leave, O_WRONLY | O_CREAT | O_CLOEXEC, 0644) : -1;
        if (fd >= 0) close(fd);
        else if (file(leave, sizeof leave, TG_FPVOS_LOCK_FILE) != 0 || radio_end_holder(leave, "fpvos_view") != 0) /* no room for the file */
            TG_LOG(H, TG_WARN, "the session cannot be told to end");
        break;
    default:
        break;
    }
}

/* While no session runs: nothing of an ended one is left for the home screen, and the console does not send the user to
 * Select Aircraft, where we have no row now. A failure stays there until the next session. */
static void idle_step(const char *status) {
    static const char text[] = "tone=grey\nvalue=Off\nshort=Off\npill=picture grey -\n";
    static int failed;
    fpvos_home_status_drop(TG_PATH_RUN);
    radio_pause_gone(FPVOS_HOME_ME);
    if (failed || access(status, F_OK) == 0) return;
    if (tg_status_store(status, text) != 0) {
        failed = 1;
        TG_LOG(H, TG_WARN, "no status for the console");
    }
}

static int session_runs(void) {
    char lock[256];
    return file(lock, sizeof lock, TG_FPVOS_LOCK_FILE) == 0 && radio_session_held(lock);
}

static void *guard_thread(void *arg) {
    (void)arg;
    char radio[256], lock[256], flying[256], status[256];
    if (file(radio, sizeof radio, TG_FPVOS_RADIO_FILE) || file(lock, sizeof lock, TG_FPVOS_LOCK_FILE) ||
        file(flying, sizeof flying, TG_FPVOS_FLYING_FILE) || file(status, sizeof status, TG_HOME_STATUS)) return NULL;
    (void)unlink(flying);
    if (!fpvos_lock_held(lock)) (void)unlink(status); /* why an earlier session failed */
    char listener[256];
    if (file(listener, sizeof listener, RADIO_LISTENER_FILE) != 0 || radio_listener_say(listener) != 0) TG_LOG(H, TG_WARN, "the search for drones cannot be told that we know it");
    int ui = 0, told = 0;
    const int managed = radio_managed();
    for (;;) {
        if (!ui && stock_osd_start(H) == 0) {
            ui = 1;
            record_start(H);
        }
        const int on = radio_session_held(lock);        /* restore_step() looks at the lock itself: a listener has it, too */
        int homes = ui && on && record_home(1);         /* settled before a key can come, */
        stock_osd_session(on);
        if (ui && !on) homes = record_home(0);          /* and let go after the last one */
        if (ui) {
            stock_osd_watch();
            record_step(on);
        }
        if (stock_osd_ui_runs()) camera_view_ready();
        camera_view_step(on);
        const int refused = on && camera_view_refused();
        if (refused && !told) stock_osd_say(STOCK_OSD_SAY_CAMERA, 0);
        told = refused;
        flying_step(flying);
        if (managed) obey_step(on);
        if (managed && ui && !homes) home_record_step(on);
        if (managed && !on) idle_step(status);
        if (managed) hung_step(on);
        if (managed) unhang_step(on, lock);
        restore_step(radio, lock);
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
    snprintf(g_bin, sizeof g_bin, "%s/bin/fpvos_view", files);
    camera_view_start(H, g_run, session_runs);
    if (pthread_create(&t, NULL, guard_thread, NULL) == 0) pthread_detach(t);
    else TG_LOG(H, TG_ERROR, "no guard: a killed session would keep the radio until a restart");
}
