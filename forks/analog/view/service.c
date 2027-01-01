// SPDX-License-Identifier: AGPL-3.0-or-later
#include "service.h"
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#include "../capture.h"
#include "../files_lock.h"
#include "../radio_between.h"
#include "../radio_obey.h"
#include "../radio_drone.h"
#include "../gen/tg_analog_contract.h"
#include "leftover.h"
#include "alive.h"
#include "ddr.h"
#include "gfsk.h"
#include "load.h"
#include "logstamp.h"
#include "radio.h"
#include "ready.h"
#include "scan.h"
#include "settings.h"
#include "step.h"
#include "trim.h"
#include "tg_contract.h"
#include "tg_oom.h"
#ifdef TG_SIDE_BUILD
#include "side_switch.h"
#ifndef SERVICE_PLAIN
#define SERVICE_PLAIN(hook, dir) side_plain(hook, dir)
#endif
#define SIDE_LOADED(dir) (side_unmark(dir, SIDE_OUT), side_unmark(dir, SIDE_SENDS))      /* a radio loaded anew has all four antennas, and is silent */
#define SIDE_DOUBTED(dir) side_marked(dir, SIDE_SENDS)
#else
#define SIDE_DOUBTED(dir) 0
#define SIDE_LOADED(dir) ((void)0)
#endif
#define GOES_ON_ANY (-1)

#ifndef SERVICE_MS                      /* the host test runs on a faster clock */
#define SERVICE_MS(x) (x)
#endif
#ifndef SERVICE_UP_MS
#define SERVICE_UP_MS() mono_ms()
#endif
#ifndef SERVICE_SETTINGS
#define SERVICE_SETTINGS TG_PATH_CONFIG "/" SETTINGS_FILE
#endif
#ifndef SERVICE_DDR
#define SERVICE_DDR TG_POWER_DDR_DEVFREQ
#endif
#define POLL_MS     SERVICE_MS(100)
#define UNREAD_MS   10000               /* for the first command, while the storage is slow. files_lock() waits half a second each time */
#define UNSAID_MS   SERVICE_MS(200)     /* for a picture's program that is told: not this time (ready.h) */
#define QUIT_MS     SERVICE_MS(900)     /* for a child to stop by itself; tgd gives us 3 s in all */
#define KILL_MS     SERVICE_MS(2000)    /* a killed one is gone at once, unless it is in a driver */
#define PANEL_MS    SERVICE_MS(700)     /* for the child that puts the panel's mode back (panel_back) */
#define STALE_MS    SERVICE_MS(4000)    /* the picture gives a sign of life every second (alive.h) */
#define STALE_NEW_MS SERVICE_MS(6000)   /* while it starts: the radio's stream may take two tries before the first one */
#define NEW_MS      SERVICE_MS(10000)
#define STEADY_MS   SERVICE_MS(30000)   /* ran this long: earlier failures don't count */
#define MAX_FAILS   4

typedef enum { W_NOTHING, W_DIGITAL, W_VIEW, W_SCAN } what_t;
typedef struct { what_t what; int mhz, common, live; uint64_t req_id; char name[8]; } want_t;

static struct { char cmd[300], status[300], scan[300], conf[300], radio[300], flying[300], lock[300], list[300], child[300], want[300], ddr[300]; } F;

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void say(const char *f, ...) {
    char b[512];
    va_list a;
    va_start(a, f);
    int k = snprintf(b, sizeof b, "service: ");
    k += vsnprintf(b + k, sizeof b - (size_t)k, f, a);
    va_end(a);
    if (k >= (int)sizeof b - 1) k = (int)sizeof b - 2;
    b[k++] = '\n';
    (void)!write(STDERR_FILENO, b, (size_t)k);       /* one write: a line another process prints cannot land inside it */
}

static int put(const char *path, const char *text) {
    return files_replace(path, text, strlen(text));
}

static ssize_t get(const char *path, char *b, size_t n) {
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    ssize_t k = fd >= 0 ? read(fd, b, n - 1) : -1;
    if (fd >= 0) close(fd);
    b[k > 0 ? k : 0] = 0;
    return k;
}

static void state(const char *s) {
    char t[64];
    if (get(F.status, t, sizeof t) > 0 && !strncmp(t, "state=viewing\n", 14)) setenv(VIEW_SEEN_ENV, "1", 1);
    snprintf(t, sizeof t, "state=%s\nlink=0\n", s);
    put(F.status, t);
}

/* For the home screen, where there is one (radio_obey.h): why it ends */
#define RADIO_ME "analog"
static void why(const char *text) {
    if (radio_why_say(RADIO_ME, text) != 0) say("the home screen cannot be told: %s", text);
}
/* Told to end past the home screen: an aircraft was picked in DJI's list, or Digital in the channel list. Not a signal: that is tgd's, when DJI's UI died and
 * everything of ours ends with it. The user did not mean that, and the home screen brings us back afterwards */
static void left(void) {
    if (radio_managed() && radio_is_wanted(RADIO_ME) && radio_left_say(RADIO_ME) != 0) say("the home screen cannot be told that this end is meant");
}

/* ---- commands ---- */
static want_t parse(const char *line) {
    want_t w = { .what = W_NOTHING };
    char band;
    int ch, mhz;
    if (!strncmp(line, "set-mode digital", 16)) w.what = W_DIGITAL;
    else if (!strncmp(line, "search live ", 12)) {
        char scope[16];
        unsigned long long id = 0;
        const int n = sscanf(line + 12, "%15s %llx", scope, &id);
        if (n >= 1 && (!strcmp(scope, "common") || !strcmp(scope, "all"))) {
            w.what = W_SCAN;
            w.live = 1;
            w.common = !strcmp(scope, "common");
            w.req_id = n >= 2 ? (uint64_t)id : 0;
        }
    }
    else if (!strncmp(line, "search ", 7)) { w.what = W_SCAN; w.common = !strncmp(line + 7, "common", 6); }
    else if (sscanf(line, "set-mode analog band %c ch %d freq %d", &band, &ch, &mhz) == 3 && mhz >= 5470 && mhz <= 5969 && ch >= 1 && ch <= 8) {
        w.what = W_VIEW;
        w.mhz = mhz;
        snprintf(w.name, sizeof w.name, "%c%d", band, ch);
    }
    return w;
}

/* The last command counts */
static int take(want_t *w) {
    static char b[65536];
    struct stat st;
    int got = 0;
    if (stat(F.cmd, &st) != 0) return 0;
    const int lock = files_lock(F.cmd);
    if (lock < 0) return 0;                     /* in the next round */
    if (st.st_size >= (off_t)sizeof b) say("a long command file, only its beginning is read");
    get(F.cmd, b, sizeof b);
    unlink(F.cmd);
    close(lock);
    for (char *save = NULL, *l = strtok_r(b, "\r\n", &save); l; l = strtok_r(NULL, "\r\n", &save)) {
        want_t n = parse(l);
        if (n.what == W_NOTHING) say("not understood: %.60s", l);
        else { *w = n; got = 1; }
    }
    return got;
}

/* ---- the child ---- */
/* What we and our children print goes to one file, opened by the UI; DJI's display library adds a line a second. In the
 * running service it reaches the file through logstamp.c, which keeps the file small itself; here stderr is the file
 * where the tests give it one. */
static void log_cap(int fd, off_t max) {
    struct stat s;
    if (fstat(fd, &s) == 0 && S_ISREG(s.st_mode) && s.st_size > max && ftruncate(fd, 0) == 0) lseek(fd, 0, SEEK_SET);
}

static int g_alive = -1;                /* the picture's signs of life; one for all of this service's pictures */
/* ready: the end the picture waits at for its "go" (ready.h); -1: it starts at once */
static pid_t spawn(const char *self, const want_t *w, int ready) {
    char mhz[16], req[24], exe[300], alive[16], go[16];
    if (w->what == W_VIEW && g_alive < 0 && (g_alive = alive_new()) < 0) return -1;
    (void)alive_seen(g_alive);          /* the picture before this one */
    const ssize_t k = readlink(self, exe, sizeof exe - 1);      /* by its real name, for ps */
    if (k > 0) { exe[k] = 0; self = exe; }
    snprintf(mhz, sizeof mhz, "%d", w->mhz);
    snprintf(req, sizeof req, "%llx", (unsigned long long)w->req_id);
    snprintf(alive, sizeof alive, "%d", g_alive);
    snprintf(go, sizeof go, "%d", ready);
    const char *view[] = { self, "-f", mhz, "-s", F.status, "-n", w->name, "-l", alive, ready >= 0 ? "-p" : NULL, go, NULL };
    const char *scan[] = { self, "scan", w->live ? F.status : F.scan, w->common ? "common" : "all",
                           w->live ? "live" : NULL, w->live && w->req_id ? req : NULL, NULL };
    const pid_t us = getpid(), p = fork();
    if (p == 0) {
        prctl(PR_SET_PDEATHSIG, SIGTERM);       /* a killed service takes the picture with it */
        if (getppid() != us) _exit(127);        /* it was killed before that */
        if (w->what == W_VIEW && alive_keep(g_alive) < 0) _exit(127);
        if (ready >= 0 && ready_keep(ready) < 0) _exit(127);
        logstamp_child();
        tg_oom_raise(TG_OOM_RECEIVER);          /* not the service: it gives the radio back when the picture was ended */
        execv(self, (char *const *)(w->what == W_VIEW ? view : scan));
        _exit(127);
    }
    if (p > 0 && leftover_note(F.child, p) != 0) say("%s cannot be written: a picture that hangs would outlive a crash", F.child);
    return p;
}

/* The picture's program that gets ready while the radio loads. It has nothing of the panel or the radio before its "go", so it is
 * ended without the panel being put back: that is still DJI's, or the home screen's. */
static struct { pid_t pid; int go; } g_early = { 0, -1 };
static void early_begin(const char *self, const want_t *w) {
    int p[2];
    if (pipe2(p, O_CLOEXEC) < 0) return;                /* then it starts after the load, as without this */
    const pid_t pid = spawn(self, w, p[0]);
    close(p[0]);
    if (pid <= 0) { close(p[1]); return; }
    g_early.pid = pid; g_early.go = p[1];
}
static void early_end(void) {
    if (!g_early.pid) return;
    const pid_t p = g_early.pid;
    close(g_early.go);                  /* "not this time": it ends by itself, not in the middle of a call to DJI's display library */
    g_early.pid = 0; g_early.go = -1;
    for (int64_t end = mono_ms() + UNSAID_MS; mono_ms() <= end; usleep(2000)) if (waitpid(p, NULL, WNOHANG) == p) return;
    kill(p, SIGKILL);
    for (int64_t end = mono_ms() + QUIT_MS; waitpid(p, NULL, WNOHANG) == 0; usleep(5000))
        if (mono_ms() > end) { say("pid %d, not yet a picture, does not end", (int)p); return; }
}
/* The radio runs: the program that waited is the picture now. 0: there is none, or it died meanwhile */
static pid_t early_go(void) {
    const pid_t p = g_early.pid;
    if (!p) return 0;
    if (ready_go(g_early.go) < 0) { say("the picture's program ended before the radio was loaded"); early_end(); return 0; }
    close(g_early.go);
    g_early.pid = 0; g_early.go = -1;
    return p;
}

/* The panel's clock to its own rate, for a picture that could not do it. Where that fails it stays within the range
 * it is moved in until the next picture starts or the goggles do: no reason to keep the radio, so it is only said. */
static void clock_back(void) {
    if (trim_back() == -2) say("the panel's clock could not be put back: it stays as the picture left it");
}

/* A picture that was killed left the panel's clock as it had it, and the panel in a mode of ours (screen.c, MODE_OWN) or, in PAL
 * on the Goggles N3, in DJI's 50 Hz mode. The next picture would put that right at its own end, but there may be none: when DJI's
 * UI ends too, tgd stops the service at once. A child does it: DJI's display library belongs in no process that has to go on. */
static const char *g_self;
static int g_panel_ours;                /* a picture had the panel, and nobody has put its mode back yet */
static void panel_back(void) {
    const pid_t p = fork();
    if (p == 0) {
        logstamp_child();
        execl(g_self, g_self, "panel", (char *)NULL);
        _exit(127);
    }
    int st = -1;
    for (int64_t end = mono_ms() + PANEL_MS; p > 0 && waitpid(p, &st, WNOHANG) != p; usleep(10000))
        if (mono_ms() > end) { kill(p, SIGKILL); waitpid(p, &st, 0); break; }
    if (st) say("the panel's mode may not be what it was (%d)", st);
    g_panel_ours = st != 0;
    clock_back();
}

/* A picture that ends like this has put the panel back itself */
static int ended_well(int st) { return WIFEXITED(st) && (WEXITSTATUS(st) == 0 || WEXITSTATUS(st) == VIEW_RESTART || WEXITSTATUS(st) == VIEW_COVERED || WEXITSTATUS(st) == VIEW_PLAIN); }
static int g_child_views;                /* the child is a picture, not a scan */
static void child_ended(int st) {
    if (!ended_well(st)) panel_back();
    else if (g_child_views) g_panel_ours = 0;
}

static void finish(pid_t p) {
    if (p <= 0) return;
    kill(p, SIGTERM);
    for (int64_t end = mono_ms() + QUIT_MS; mono_ms() < end; usleep(10000)) {
        int st;
        if (waitpid(p, &st, WNOHANG) != p) continue;
        child_ended(st);         /* or it died on its way out */
        return;
    }
    say("pid %d does not stop; killing it", (int)p);
    kill(p, SIGKILL);
    waitpid(p, NULL, 0);
    panel_back();
}

/* ---- the radio's park (load.c radio_hold, ddr.h) ---- */
/* DDR back, then whatever handled the crash before (the platform's crash dump, or the default), with the fault's own
 * siginfo */
static const int CRASH_SIGS[] = { SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT };
static struct sigaction g_crash_old[sizeof CRASH_SIGS / sizeof *CRASH_SIGS];

static void on_crash(int sig, siginfo_t *info, void *uc) {
    ddr_back_crash();
    for (unsigned i = 0; i < sizeof CRASH_SIGS / sizeof *CRASH_SIGS; i++) {
        if (CRASH_SIGS[i] != sig) {
            continue;
        }
        const struct sigaction old = g_crash_old[i];
        sigaction(sig, &old, NULL);
        if (old.sa_flags & SA_SIGINFO) {
            old.sa_sigaction(sig, info, uc);
            return;
        }
        if (old.sa_handler != SIG_DFL && old.sa_handler != SIG_IGN) {
            old.sa_handler(sig);
            return;
        }
    }
    raise(sig);
}

static void crash_path(void) {
    struct sigaction a = { .sa_sigaction = on_crash, .sa_flags = SA_SIGINFO | SA_NODEFER };
    for (unsigned i = 0; i < sizeof CRASH_SIGS / sizeof *CRASH_SIGS; i++) {
        sigaction(CRASH_SIGS[i], &a, &g_crash_old[i]);
    }
}

/* DDR down, with the crash handler that puts it back installed the first time */
static void ddr_lower(void) {
    static int crash_set;
    if (!crash_set) {
        crash_path();
        crash_set = 1;
    }
    ddr_down();
}

typedef struct {
    int parked;                         /* the radio is held in reset (radio_hold) */
    int refused;                        /* radio_hold failed: no park until it is no longer asked for */
    want_t on;                          /* the channel in the parked status; W_NOTHING until a park's first round */
} park_t;
enum { PARK_HELD = 1, PARK_MOVED = 2 };

/* One round of the park: asked for by the request file, on a picture, with no O4 aircraft armed. ours: the radio is
 * ours and its last load did not fail (DJI's service may run otherwise). PARK_MOVED: the park began or ended, and the
 * picture with it; PARK_HELD: parked, nothing more this round. */
static int park_step(park_t *k, int ours, const want_t *w, pid_t *child) {
    const int asked = access(F.want, F_OK) == 0;
    if (!asked) {
        k->refused = 0;
    }
    const int park = asked && ours && !k->refused && w->what == W_VIEW && access(F.flying, F_OK) != 0;
    int r = 0;
    if (park && !k->parked) {
        say("park: the picture ends, the radio is held in reset");
        finish(*child);
        *child = 0;
        r = PARK_MOVED;
        if (access(F.flying, F_OK) == 0) {      /* armed while the picture ended */
            say("park: an O4 aircraft is armed, the picture starts again");
            return r;
        }
        k->parked = radio_hold() == 0;
        k->refused = !k->parked;
        if (k->refused) {
            say("park: the radio could not be held in reset, the picture starts again");
            return r;
        }
        ddr_lower();
    }
    if (k->parked && !park) {
        say("park: released, the radio starts again for the picture");
        k->parked = 0;
        r = PARK_MOVED;
    }
    if (!k->parked) {
        ddr_back();
        k->on.what = W_NOTHING;
        return r;
    }
    if (k->on.mhz != w->mhz || strcmp(k->on.name, w->name) != 0 || k->on.what != W_VIEW) {
        char t[128];
        snprintf(t, sizeof t, "state=parked\nlink=0\nvideo=0\nchannel=%s\nfreq_mhz=%d\n", w->name, w->mhz);
        if (put(F.status, t) == 0) {
            k->on = *w;                 /* else again in the next round */
        }
    }
    return r | PARK_HELD;
}

/* Gave up: the UI should not try again by itself */
static void forget_mode(void) {
    const int lock = files_lock(F.conf);
    if (lock < 0) return;
    if (files_missing(F.cmd)) files_mode_locked(F.conf, 0);
    close(lock);
}

static int ours(void) {                 /* before the radio is touched */
    char a[64];
    get("/proc/sys/kernel/random/boot_id", a, sizeof a);
    return put(F.radio, a);
}

/* DJI's firmware or, where Home has named the next receiver, the radio at rest for it. 0: it is as it should be */
static int hand_back(int wait, int streamed) {
    if (wait && streamed && radio_next_peer(RADIO_ME)) {
        if (radio_rest() == 0 && radio_between_say(RADIO_ME) == 0) { say("the radio rests for the next receiver"); return 0; }
        say("the radio cannot be left at rest");
    }
    if (radio_stock(wait) != 0) return -1;
    unlink(F.radio);
    return 0;
}

static int list_open(void) {
    const int fd = open(F.list, O_RDWR | O_CLOEXEC);
    if (fd < 0) return 0;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

/* ---- the scanner's build (side_switch.h) ---- */
#ifdef TG_SIDE_BUILD
#define SIDE_TRIES 2
static void want_line(const want_t *w, char *out, size_t cap) {
    if (w->what == W_VIEW) snprintf(out, cap, "set-mode analog band %c ch %c freq %d\n", w->name[0], w->name[1], w->mhz);
    else if (w->live && w->req_id) snprintf(out, cap, "search live %s %llx\n", w->common ? "common" : "all", (unsigned long long)w->req_id);
    else snprintf(out, cap, "search %s%s\n", w->live ? "live " : "", w->common ? "common" : "all");
}

/* Once, with no child left: the usual program goes on with the same order. A newer one that lies there counts more. Comes back when that is
 * not possible: then this one tries on */
static void usual_instead_of_us(int *asked, int held, const char *hook, const char *now_dir, const want_t *w) {
    char line[96];
    if ((*asked)++) return;
    say("the background scan's program failed: the usual one goes on without the scan");
    want_line(w, line, sizeof line);
    const int lock = files_lock(F.cmd), ours = lock >= 0 && files_missing(F.cmd) && put(F.cmd, line) == 0;
    if (lock >= 0) close(lock);
    ddr_back();
    logstamp_stop();
    SERVICE_PLAIN(hook, now_dir);
    logstamp_start(held);
    if (ours) unlink(F.cmd);
    say("the usual program cannot be started");
}
#define USUAL_INSTEAD(when) do { if (when) usual_instead_of_us(&usual_asked, lock, hook, now_dir, &want); } while (0)
#else
#define USUAL_INSTEAD(when) do { (void)(when); (void)usual_asked; } while (0)
#define SIDE_TRIES 0
#endif

int service(const char *dir, const char *now_dir, const char *self, const char *hook, volatile int *stop) {
    want_t want = { .what = W_NOTHING }, now = want;
    pid_t child = 0;
    int fails = 0, rc = 0, paused = 0, taken, unfit;             /* unfit: the last load failed */
    int usual_asked = 0, broke = 0;     /* failures of this service in all, also after a while without one */
    int hushed = 0;                     /* DJI's 2.4 GHz module was asked to be quiet, once */
    int live_had_list = 0, live_lost = 0;
    park_t pk = { .on = { .what = W_NOTHING } };
    /* spent: since its load the radio streamed 20 MHz, or gave a search nothing. A 10 MHz stream then gets no samples
     * until the radio is loaded again. */
    int spent;
    int goes_on;                        /* MHz of a picture that ended by itself and only begins again; 0: none */
    /* touched: this service has had the radio, and not only its lock. refused: another receiver has it, so it is left alone */
    int touched = 0, refused = 0;
    int64_t since = 0, sign = 0;        /* when the child started, and when it last gave a sign of life */
    const struct { char *p; const char *dir, *n; } names[] = { { F.cmd, now_dir, "analog.cmd" }, { F.status, now_dir, "analog.status" },
        { F.radio, now_dir, SERVICE_RADIO }, { F.flying, now_dir, FILES_FLYING }, { F.child, now_dir, LEFTOVER_FILE },
        { F.want, now_dir, TG_POWER_REQUEST_FILE }, { F.ddr, now_dir, TG_POWER_DDR_SAVED },
        { F.scan, dir, "scan-results.txt" }, { F.conf, dir, "analog.conf" }, { F.lock, dir, SERVICE_LOCK }, { F.list, dir, SERVICE_LIST } };
    g_self = self;
    unsetenv(VIEW_SEEN_ENV);
    for (unsigned i = 0; i < sizeof names / sizeof *names; i++) snprintf(names[i].p, sizeof F.cmd, "%s/%s", names[i].dir, names[i].n);

    const int lock = open(F.lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    int held = -1;                      /* who only looks whether a service runs holds it for a moment too */
    for (int i = 0; lock >= 0 && i < 20 && (held = flock(lock, LOCK_EX | LOCK_NB)) < 0; i++) usleep(10000);
    if (held < 0) {
        if (lock >= 0) close(lock);
        return 0;
    }
    logstamp_start(lock);               /* only the admitted service may reset the logs */
    step_is("starting");
    int64_t told = 0;                   /* the last sign of life, for entry.c (step.h) */
    const int64_t began = step_ms();
    ddr_init(SERVICE_DDR, F.ddr, "/proc/sys/kernel/random/boot_id", TG_POWER_DDR_HZ);
    ddr_recover();
    const int note = radio_note_kind(F.radio);
    taken = note != RADIO_NOTE_NONE;    /* by a service that was killed: its child may still be there. Or the radio rests */
    if (!taken) unlink(F.radio);
    spent = taken;                      /* how a killed service's child streamed is not known */
    goes_on = note == RADIO_NOTE_OURS ? GOES_ON_ANY : 0;       /* nor on which channel */
    g_panel_ours = taken;               /* nor how it left the panel */

    /* Two pictures are never on the screen at once, and the radio's samples go to one program */
    const int last = leftover_end(F.child, QUIT_MS, KILL_MS, stop);
    if (last == LEFTOVER_KILLED) { say("the picture of the service before this one hung: killed"); panel_back(); }
    if (last == LEFTOVER_STAYS) { say("the picture of the service before this one hangs and cannot be ended"); if (!*stop) why("The last picture hangs. Restart the goggles"); rc = 1; }
    /* nor whether its load failed: DJI's firmware may be the one that runs. Only now: while its picture had the radio, nobody else could ask */
    unfit = taken && !radio_hooked();

    while (!*stop && last != LEFTOVER_STAYS) {
        log_cap(STDERR_FILENO, TG_LIMIT_LOG_BYTES);
        if (step_ms() - told >= 1000) { told = step_ms(); step_is(child ? "watching" : "waiting"); }
        if (take(&want)) { fails = 0; start_begin(); say("asked for %s", want.what == W_VIEW ? want.name : want.what == W_SCAN ? (want.live ? "live spectrum" : "a search") : "digital"); now.what = W_NOTHING; }
        /* Started for a command that it cannot take yet: the UI saves the channel, under the same lock. Not a wish for DJI's firmware */
        if (want.what == W_NOTHING && !files_missing(F.cmd) && step_ms() - began < UNREAD_MS) {
            usleep(POLL_MS * 1000);
            continue;
        }
        if (want.what == W_DIGITAL) left();
        if (want.what == W_DIGITAL || want.what == W_NOTHING) break;

        const int parking = park_step(&pk, taken && !unfit, &want, &child);
        if (parking & PARK_MOVED) {
            now.what = W_NOTHING;
            paused = 0;                 /* a list still open on release pauses anew */
        }
        if (parking & PARK_HELD) {
            usleep(POLL_MS * 1000);
            continue;
        }

        if (want.what == W_VIEW && list_open()) {
            if (child || !paused) { finish(child); child = 0; now.what = W_NOTHING; state("paused"); }
            paused = 1;
            goes_on = 0;
            if (taken && !unfit && SIDE_DOUBTED(now_dir)) {        /* the picture is over: now, not when the list closes */
                say("after a background scan: the radio is loaded again");
                if ((unfit = radio_load(hook, stop) < 0) == 0) { SIDE_LOADED(now_dir); spent = 0; }
            }
            usleep(POLL_MS * 1000);
            continue;
        }
        paused = 0;
        if (now.what == W_NOTHING) {
            finish(child);
            child = 0;
            state("starting");
            const int stock = !taken;
            /* the last gate, whoever asked; after a failed load too, which may have left DJI's service running */
            if ((stock || unfit) && access(F.flying, F_OK) == 0) {
                say("an O4 aircraft is armed: the radio stays with it");
                why("Not available: drone armed");
                forget_mode();
                break;
            }
            const int rests = !touched && note == RADIO_NOTE_BETWEEN;
            if ((!taken || rests) && ours() < 0) {         /* once: later the storage may be full, and the note is there */
                say("%s: %s", F.radio, strerror(errno)); why("The goggles' storage cannot be written"); rc = 1; break; }
            taken = 1;
            if (!touched) {
                step_is("waiting for the other receiver");
                if (radio_between_over(RADIO_ME, stop) < 0) { refused = 1; break; }
                touched = 1;
            }
            analog_settings_t set;
            char drone[RADIO_DRONE_MAX], boot[64];
            radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
            const int own = want.what == W_VIEW && radio_drone_load(RADIO_ROOT "/" RADIO_DRONE_FILE, boot, RADIO_ME, want.name, drone);
            settings_read_drone(SERVICE_SETTINGS, own ? drone : NULL, NULL, &set);
            const int wide = want.what == W_VIEW && set.wide;   /* a search is always 10 MHz (radio.h) */
            /* not for a picture that only begins again: its drone may fly */
            const int doubted = SIDE_DOUBTED(now_dir) && !(want.what == W_VIEW && (goes_on == GOES_ON_ANY || want.mhz == goes_on));
            goes_on = 0;
            if (stock || unfit || fails >= 2 || !radio_hooked() || (spent && !wide) || doubted) {
                say(spent && !wide ? "loading the radio again for 10 MHz" : "loading the radio");
                /* past the gate, and only for the first try: after a failed load everything goes the old way, the gate first */
                if (set.early_start && want.what == W_VIEW && !unfit && !fails) early_begin(self, &want);
                if ((unfit = radio_load(hook, stop) < 0)) {
                    early_end();
                    if (*stop) break;
                    if (++fails >= MAX_FAILS) { why("The radio did not start"); rc = 1; break; }
                    USUAL_INSTEAD(++broke >= SIDE_TRIES);
                    continue;
                }
                spent = 0;
                SIDE_LOADED(now_dir);
                if (*stop) { early_end(); break; }      /* told to end while the radio loaded: no picture for a moment */
            }
            if (want.what == W_SCAN) state("searching");
            if ((child = early_go()) == 0 && (child = spawn(self, &want, -1)) < 0) { child = 0; rc = 1; break; }
            start_over();
            spent |= wide;
            g_child_views = want.what == W_VIEW;
            g_panel_ours |= g_child_views;
            now = want;
            live_had_list = want.what == W_SCAN && want.live && list_open();
            live_lost = 0;
            since = sign = mono_ms();
        }
        if (!hushed && SERVICE_UP_MS() >= TG_GFSK_UP_MS) {
            hushed = 1;
            say(gfsk_quiet() == 0 ? "the 2.4 GHz module is quiet" : "the 2.4 GHz module stays on");
        }
        if (child && now.what == W_VIEW && alive_seen(g_alive)) sign = mono_ms();
        int st;
        if (child && waitpid(child, &st, WNOHANG) == child) {
            child = 0;
            if (now.what == W_VIEW) child_ended(st);
            if (now.what == W_SCAN && WIFEXITED(st) && WEXITSTATUS(st) == 0) state("searched");     /* and wait for the choice */
            else if (now.what == W_SCAN && now.live && WIFEXITED(st) && WEXITSTATUS(st) == SCAN_NO_IPC) {
                /* Spectrum snapshot IPC failure is not a radio fault; keep saved analog mode intact. */
                say("live spectrum output unavailable");
                put(F.status, "state=searched\nlive_error=1\nlink=0\n");
            } else if (now.what == W_VIEW && WIFEXITED(st) && WEXITSTATUS(st) == VIEW_RESTART) {
                say("a setting changed: the picture starts again");
                goes_on = now.mhz;
                now.what = W_NOTHING;
            } else if (now.what == W_VIEW && WIFEXITED(st) && WEXITSTATUS(st) == VIEW_PLAIN) {
                say("after a background scan: the radio is loaded again");
                USUAL_INSTEAD(1);
                unfit = 1;
                now.what = W_NOTHING;
            } else if (now.what == W_VIEW && WIFEXITED(st) && WEXITSTATUS(st) == VIEW_COVERED) {
                say("DJI's camera view stays open: no picture");
                why("Close the camera view first (double tap)");
                rc = 1;
                break;
            } else {
                if (mono_ms() - since > STEADY_MS) fails = 0;
                fails++;
                if (now.what == W_SCAN && WIFEXITED(st) && WEXITSTATUS(st) == SCAN_DEAF) spent = 1;
                if (WIFSIGNALED(st)) say("the %s died of signal %d (%d)", now.what == W_VIEW ? "picture" : "search", WTERMSIG(st), fails);
                else say("the %s ended with %d (%d)", now.what == W_VIEW ? "picture" : "search", WEXITSTATUS(st), fails);
                if (fails >= MAX_FAILS) { why(now.what == W_VIEW ? "The picture failed several times" : "The scan failed several times"); rc = 1; break; }
                USUAL_INSTEAD(++broke >= SIDE_TRIES);
                if (now.what == W_VIEW) goes_on = now.mhz;
                now.what = W_NOTHING;
            }
        } else if (child && now.what == W_SCAN && now.live && (now.req_id != 0 || live_had_list)) {
            if (!list_open()) {
                if (++live_lost >= 2) {
                    say("live spectrum requester gone: stopping sweep");
                    finish(child);
                    child = 0;
                    state("searched");
                }
            } else {
                live_lost = 0;
            }
        } else if (child && now.what == W_VIEW && mono_ms() - sign > (sign - since < NEW_MS ? STALE_NEW_MS : STALE_MS)) {
            say("the picture hangs");
            kill(child, SIGKILL);       /* seen as died in the next round */
        }
        usleep(POLL_MS * 1000);
    }
    step_is("ending");
    /* only here to put DJI's firmware back, and another receiver runs meanwhile: the radio is not ours to reset */
    if (taken && !touched && !refused && radio_managed() && radio_peer_running(RADIO_ME)) refused = 2;
    if (refused) {
        say("another receiver has the radio: it is left alone");
        if (refused == 1 && !*stop) { why("Another receiver still has the radio"); rc = 1; }
        if (refused == 1 && note != RADIO_NOTE_OURS) { unlink(F.radio); g_panel_ours = 0; }
        taken = 0;
    }
    if (taken) gfsk_back();             /* first: it takes no time, and tgd may not leave us any */
    ddr_back();
    if (capture_full(0) == CAPTURE_CHANGED) say("DJI's screen capture is as it was");      /* the UI ended while recording */
    finish(child);
    if (last == LEFTOVER_STAYS) clock_back();           /* the panel is in the hands of a driver that hangs: another program would hang with it */
    else if (taken && g_panel_ours) panel_back();       /* a killed service's picture, or it did not work before */
    else if (taken) clock_back();       /* digital gets the panel's clock as it was, whatever became of the picture */
    if (taken && unfit && access(F.flying, F_OK) == 0) say("the radio is put back once the aircraft is disarmed");    /* entry.c sees to it */
    else if (taken) {
        say(rc ? "giving up, back to digital" : "back to digital");
        if (hand_back(!*stop, touched && !rc && !SIDE_DOUBTED(now_dir)) != 0) rc = 1;
    }
    if (last != LEFTOVER_STAYS) unlink(F.child);
    capture_full(0);                    /* again: until here the UI could start another, and the first may have failed */
    if (rc) forget_mode();
    state(rc ? "failed" : "digital");
    step_is("ended");
    logstamp_stop();
    if (g_alive >= 0) close(g_alive);
    g_alive = -1;
    close(lock);
    return rc;
}
