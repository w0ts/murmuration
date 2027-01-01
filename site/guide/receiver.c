/*
 * receiver.c: the smallest receiver that does what Home asks for. Its radio is made up: a file. Try it: sh site/guide/try.sh
 *
 *   receiver watch    in a real plugin: a thread of the library inside DJI's user interface. Starts the program, ends one that hangs, and
 *                     cleans up after a crash
 *   receiver run      the program: lock, radio, status, signs, until something else is wanted
 *   receiver stock    only gives DJI its radio back, if ours is on it
 *
 * Yours to change: ME, DIR, the two limits, chip_mine() and chip_stock(), and what status_say() and the signs tell.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/wait.h>
#include <unistd.h>
#ifdef __APPLE__
#include <libproc.h>
#endif

#include "radio_between.h"
#include "radio_signs.h"
#include "radio_status.h"

#define ME     "myvideo"
#define DIR    RADIO_ROOT "/run/myvideo"
#define LOCK   DIR "/view.lock"
#define NOTE   DIR "/radio"
#define CHIP   DIR "/chip" /* the made-up radio: whose firmware is on it */
#define STATUS RADIO_ROOT "/run/radio/status"
#ifndef HANGS_RUN_MS        /* try.sh has shorter ones */
#define HANGS_RUN_MS 45000   /* told to end, and still not on its way back: killed. With a way back after it still inside Home's 80 s */
#define HANGS_STOCK_MS 45000 /* DJI's firmware takes up to 25 s. One way back that takes this long does not work any more */
#endif
#define STOCK_AGAIN_MS 5000 /* from one try to give the radio back to the next */

static volatile sig_atomic_t g_end;
static void on_end(int sig) { (void)sig; g_end = 1; }

/* A real one first stops DJI's radio service (dji_sdrs_agent) and sees that it is stopped, then loads: forks/fpvos/service/s2_loader.c */
static int chip_mine(int mhz) {
    char text[32];
    snprintf(text, sizeof text, "mine %d\n", mhz);
    return radio_text_store(CHIP, text);
}
/* A real one loads DJI's firmware, starts DJI's service, and returns 0 only when it has seen it run */
static int chip_stock(void) {
    const int fd = open(DIR "/loads", O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644); /* for try.sh: how often, and a slow radio */
    if (fd >= 0) (void)dprintf(fd, "stock\n");
    if (fd >= 0) close(fd);
    for (const int64_t from = radio_ms(); access(DIR "/slow", F_OK) == 0 && radio_ms() - from < 5000;) usleep(50000);
    return radio_text_store(CHIP, "dji\n");
}

static int dji_armed(void) { return access(RADIO_ROOT "/" RADIO_FLYING_FILE, F_OK) == 0; }

/* Into the lock's file: our number, and what we do. Whoever finds us hanging needs it, also when he did not start us. Always as long */
static void lock_say(int fd, const char *what) {
    char text[32];
    const int n = snprintf(text, sizeof text, "%10d %-5s\n", (int)getpid(), what);
    (void)!pwrite(fd, text, (size_t)n, 0);
}
/* Home takes a shared lock for a moment to see who runs. So try for a second before giving up */
static int lock_take(const char *what) {
    const int fd = open(LOCK, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    for (int i = 0; fd >= 0 && i < 20; i++, usleep(50000)) {
        if (flock(fd, LOCK_EX | LOCK_NB) != 0) continue;
        lock_say(fd, what);
        return fd;
    }
    if (fd >= 0) close(fd);
    return -1;
}
static int lock_is_held(void) {
    const int fd = open(LOCK, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}
/* A number alone could be another program's by now. On the goggles the kernel knows who holds the lock; macOS only tells which program it is */
static int is_ours(int pid) {
#ifdef __APPLE__
    char his[PROC_PIDPATHINFO_MAXSIZE], mine[PROC_PIDPATHINFO_MAXSIZE];
    return proc_pidpath(pid, his, sizeof his) > 0 && proc_pidpath(getpid(), mine, sizeof mine) > 0 && !strcmp(his, mine);
#else
    return radio_lock_holder(LOCK) == pid;
#endif
}
/* Who holds the lock. HELD: somebody, and it is not sure who: the file still has the word of the one before, say. Look again later */
typedef struct { enum { FREE, HELD, RUNS, GIVES_BACK } what; int pid; } holder;
static holder lock_holder(void) {
    char text[32], word[8];
    holder h = { FREE, 0 };
    if (!lock_is_held()) return h;
    h.what = HELD;
    if (radio_read(LOCK, text, sizeof text) <= 0 || sscanf(text, "%d %7s", &h.pid, word) != 2 || h.pid < 2) return h;
    if (!is_ours(h.pid)) return h;
    h.what = !strcmp(word, "run") ? RUNS : !strcmp(word, "stock") ? GIVES_BACK : HELD;
    return h;
}

/* DJI's firmware first, then the note: a note that stays says that there is still something to do */
static int give_back(int lock) {
    signal(SIGTERM, SIG_IGN); /* never half done */
    lock_say(lock, "stock");
    if (dji_armed() || chip_stock() != 0) return 1;
    radio_note_drop(NOTE);
    return 0;
}

static void status_say(const radio_want *w) {
    char text[256];
    snprintf(text, sizeof text, "source=%s\nchannel=%s\nmhz=%d\nvideo=1\nsignal=3\n", ME, w->channel, w->mhz);
    /* -1: nobody knows whether the drone is armed. Then there is no such line */
    if (radio_status_end(text, sizeof text, -1, radio_ms()) == 0) (void)radio_text_store(STATUS, text);
}

/* Only our own: another receiver may have written there since */
static void status_end(void) {
    char text[256], source[24];
    if (radio_read(STATUS, text, sizeof text) > 0 && radio_field(text, "source", source, sizeof source) && !strcmp(source, ME)) (void)unlink(STATUS);
    radio_signs_end(ME);
}

static int run(void) {
    signal(SIGTERM, on_end);
    const int lock = lock_take("run"); /* held until the program ends */
    radio_want w = radio_wanted_now();
    if (strcmp(w.source, ME) != 0) return 1;
    if (lock < 0) {
        (void)radio_why_say(ME, "Still busy");
        return 1;
    }
    const char *why = NULL;
    if (dji_armed()) why = "Drone armed";
    else if (w.mhz <= 0) why = "No scan";
    else if (radio_note_take(NOTE) != 0) why = "Storage error";
    else if (chip_mine(w.mhz) != 0) why = "Radio error";
    if (why) {
        (void)radio_why_say(ME, why);
        return radio_note_there(NOTE) ? give_back(lock) : 1;
    }
    radio_signs_said said = { 0 };
    unsigned refused = 0; /* the request that we could not follow: not tried again */
    for (int64_t next = 0; !g_end && !radio_is_unwanted(ME); usleep(100000)) {
        const radio_want now = radio_wanted_now();
        const int other = now.mhz != w.mhz || strcmp(now.channel, w.channel) != 0; /* two channels can have one frequency */
        if (!strcmp(now.source, ME) && now.mhz > 0 && other && now.seq != refused) {
            if (now.mhz == w.mhz || chip_mine(now.mhz) == 0) {
                w = now;
                next = 0;
            } else {
                refused = now.seq;
                (void)radio_refuse_say(ME, "Channel not changed");
            }
        }
        radio_signs s = RADIO_SIGNS_INIT;
        s.source = ME;
        s.channel = w.channel;
        s.link = 3;
        (void)radio_signs_say(&said, &s, radio_ms());
        if (radio_ms() < next) continue;
        status_say(&w);
        next = radio_ms() + RADIO_STATUS_MS;
    }
    status_end();
    return give_back(lock);
}

/* Two may start this at once, the library and the guard. So look at the note again once the lock is ours: no note, nothing to do */
static int stock(void) {
    signal(SIGTERM, SIG_IGN);
    const int lock = lock_take("stock");
    if (lock < 0) return 1;
    status_end();
    return radio_note_kind(NOTE) == RADIO_NOTE_OURS ? give_back(lock) : 0;
}

/* Out of DJI's user interface: not its child, in a session of its own, without its preloads and its open files. After fork() only calls
 * that are allowed there, for that process has many threads */
static void start(const char *me, const char *what) {
    extern char **environ;
    static char *env[256];
    int n = 0;
    for (int i = 0; environ[i] && n < 255; i++)
        if (strncmp(environ[i], "LD_PRELOAD=", 11) != 0) env[n++] = environ[i];
    env[n] = NULL;
    char *argv[] = { (char *)me, (char *)what, NULL };
    const pid_t pid = fork();
    if (pid == 0) {
        if (fork() != 0) _exit(0);
        setsid();
        const int nul = open("/dev/null", O_RDWR);
        for (int fd = 0; fd < 3 && nul >= 0; fd++) dup2(nul, fd);
        for (int fd = 3; fd < 1024; fd++) close(fd);
        execve(me, argv, env);
        _exit(127);
    }
    if (pid > 0) (void)waitpid(pid, NULL, 0);
}

/* Something else is wanted, and it still runs: SIGTERM did not help. The time counts anew for each program, and when it goes over to the way
 * back. Never while a DJI drone is armed */
typedef struct { holder who; int64_t since; } hang;
static void end_hung(hang *h, holder now) {
    if (now.what < RUNS || now.what != h->who.what || now.pid != h->who.pid || !radio_is_unwanted(ME) || dji_armed()) {
        *h = (hang){ now, radio_ms() };
        return;
    }
    if (radio_ms() - h->since >= (now.what == RUNS ? HANGS_RUN_MS : HANGS_STOCK_MS)) (void)kill(now.pid, SIGKILL);
}

static void watch(const char *me) {
    radio_obey obey = { 0 };
    radio_gap gap = { 0 };
    hang hangs = { 0 };
    int64_t stock_at = 0;
    for (;; usleep(200000)) {
        const holder h = lock_holder(); /* once a round */
        end_hung(&hangs, h);
        if (h.what == HELD || h.what == GIVES_BACK) continue; /* it is let finish; a request meanwhile is served after it */
        const int runs = h.what == RUNS;
        const radio_want w = radio_wanted_now();
        const int what = radio_obey_step(&obey, &w, ME, runs, radio_ms());
        if (what == RADIO_DO_START) start(me, "run");
        if (what == RADIO_DO_STOP) (void)kill(h.pid, SIGTERM);
        /* RADIO_DO_CHANGE: the program reads the new channel itself */
        const int note = radio_note_kind(NOTE) == RADIO_NOTE_OURS;
        if (radio_give_back(&gap, &w, ME, runs, note, dji_armed(), radio_ms()) && radio_ms() >= stock_at) {
            start(me, "stock");
            stock_at = radio_ms() + STOCK_AGAIN_MS;
        }
    }
}

int main(int argc, char **argv) {
    const char *what = argc == 2 ? argv[1] : "";
    if (!strcmp(what, "watch")) watch(argv[0]); /* does not end */
    if (!strcmp(what, "run")) return run();
    if (!strcmp(what, "stock")) return stock();
    fprintf(stderr, "receiver watch | run | stock\n");
    return 2;
}
