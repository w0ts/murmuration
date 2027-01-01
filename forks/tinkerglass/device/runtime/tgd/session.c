/*
 * Sessions: decide, stop the stock UI, run dji_glasses with the mods,
 * supervise it, and fall back to the stock UI on any failure.
 *
 * Boot sessions (tgd boot) additionally require: armed, no kill switch,
 * firmware build unchanged since install, bypass key not held, and fewer than
 * TG_LIMIT_BOOT_ATTEMPTS_MAX starts that never became healthy. Every check
 * runs before any mod code; every "no" leaves the stock UI alone and SELinux
 * enforcing. Then the switch to permissive (selinux.c), or no session at all; the flat layout
 * (TG_FLAT) runs enforcing.
 *
 * After TG_LIMIT_BOOT_ATTEMPTS_MAX failed starts, or with the bypass key, a boot goes into rescue
 * (rescue.c) if the version has one and the last rescue was answered; else the stock UI stays. One that
 * was asked for (tgd rescue) and is not possible is a normal start.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "session.h"
#include "tg_request.h"
#include "boot.h"
#include "faststart.h"

#ifdef TG_HOST
long tmo(const char *env, long dflt) {
    const char *v = getenv(env);
    return v ? atol(v) : dflt;
}
void cut_here(const char *at) {
    const char *v = getenv("TG_TEST_CUT");
    if (v && !strcmp(v, at)) kill(getpid(), SIGKILL);
}
int fail_here(const char *at) {
    const char *v = getenv("TG_TEST_FAIL");
    size_t n = strlen(at);
    for (; v && (v = strstr(v, at)); v += n)
        if (v[n] == 0 || v[n] == ',') { errno = EIO; return 1; }
    return 0;
}
#undef waitpid
pid_t test_waitpid(pid_t pid, int *status, int flags) {
    char p[TGC_PATH_MAX], name[32];
    snprintf(name, sizeof name, "/stuck.%d", (int)pid);
    tgc_path(p, sizeof p, name);
    while (pid > 0 && tgc_exists(p)) {
        if (flags & WNOHANG) return 0;
        tgc_sleep_ms(50);
    }
    return waitpid(pid, status, flags);
}
#define waitpid test_waitpid
#define UI_SETTLE_MS tmo("TG_TEST_SETTLE_MS", TG_LIMIT_UI_SETTLE_S * 1000L)
#define BYPASS_POLL_MS tmo("TG_TEST_BYPASS_MS", TG_LIMIT_BYPASS_POLL_MS)
#define RESPAWN_MS tmo("TG_TEST_RESPAWN_MS", 2000)
#define LASTED_MS tmo("TG_TEST_LASTED_MS", FAST_LASTED_MS)
#define SET_LASTED_MS tmo("TG_TEST_SET_LASTED_MS", 120000)
#define CRASH_WINDOW_MS tmo("TG_TEST_CRASH_WINDOW_MS", TG_LIMIT_CRASH_WINDOW_S * 1000L)
#define STOCK_UI_WAIT_MS tmo("TG_TEST_STOCK_WAIT_MS", TG_LIMIT_STOCK_UI_WAIT_S * 1000L)
#else
#define UI_SETTLE_MS (TG_LIMIT_UI_SETTLE_S * 1000L)
#define BYPASS_POLL_MS TG_LIMIT_BYPASS_POLL_MS
#define RESPAWN_MS 2000
#define LASTED_MS FAST_LASTED_MS
#define CRASH_WINDOW_MS (TG_LIMIT_CRASH_WINDOW_S * 1000LL)
#define SET_LASTED_MS 120000            /* a set of modules that stays healthy for so long is the last good one */
#define STOCK_UI_WAIT_MS (TG_LIMIT_STOCK_UI_WAIT_S * 1000L)
#endif

volatile sig_atomic_t g_term;
static void on_term(int sig) { (void)sig; g_term = 1; }
/* The goggles stay on, unlike after init's SIGTERM: this ends the session as `tgd stop` does. */
static volatile sig_atomic_t g_hangup;
static void on_hangup(int sig) { (void)sig; g_hangup = 1; }
void hold_hangup(int hold) {
    sigset_t s;
    sigemptyset(&s);
    sigaddset(&s, SIGHUP);
    sigprocmask(hold ? SIG_BLOCK : SIG_UNBLOCK, &s, NULL);
}

void runf(char *out, size_t n, const char *name) { tgc_join(out, n, TG_PATH_RUN, name); }
void statef(char *out, size_t n, const char *name) { tgc_join(out, n, TG_PATH_STATE, name); }

void set_last_boot(const char *what) {
    char p[TGC_PATH_MAX], ts[32], line[300];
    statef(p, sizeof p, TG_FILE_LAST_BOOT);
    tgc_iso_time(ts, sizeof ts, tgc_now_ms());
    snprintf(line, sizeof line, "%s %s\n", ts, what);
    tgc_write_str(p, line);
}

int count_write(const char *p, long v) {
    if (!fail_here("count-room") && tgc_write_long(p, v) == 0) return 0;
    int fd = open(p, O_WRONLY | O_NOFOLLOW | O_CLOEXEC);
    struct stat st;
    char b[2] = { (char)('0' + v), '\n' };
    int ok = fd >= 0 && v >= 0 && v <= 9 && fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_size == 2 &&
             pwrite(fd, b, 2, 0) == 2;
    if (ok) cut_here("count-over");
    ok = ok && fsync(fd) == 0;
    if (fd >= 0) close(fd);
    if (ok) tgc_log('W', "tgd", "no room for a new %s: written over the old one", strrchr(p, '/') + 1);
    return ok ? 0 : -1;
}

static int g_rescue_next;       /* boot: a start that fails for the last time leads to rescue */

/* A failed boot start: after the attempt ladder is used up the next boot is rescue. Without one
 * the trigger goes, so the unit boots the stock UI until someone arms boot start again. */
static void boot_failed(const char *what) {
    char p[TGC_PATH_MAX];
    statef(p, sizeof p, TG_FILE_ATTEMPTS);
    long attempts = tgc_read_long(p, TG_LIMIT_BOOT_ATTEMPTS_MAX);
    if (attempts >= TG_LIMIT_BOOT_ATTEMPTS_MAX && g_rescue_next) {
        char line[120];
        snprintf(line, sizeof line, "%s, rescue mode on the next boot", what);
        set_last_boot(line);
    } else if (attempts >= TG_LIMIT_BOOT_ATTEMPTS_MAX) {
        boot_trigger_remove();
        set_last_boot("failed: boot start paused until `tg arm`");
    } else {
        char line[120];
        snprintf(line, sizeof line, "%s, retrying on the next boot", what);
        set_last_boot(line);
    }
}

/* A good boot start: the attempt it counted is given back. */
static void boot_ok(const char *what) {
    char p[TGC_PATH_MAX];
    statef(p, sizeof p, TG_FILE_ATTEMPTS);
    if (count_write(p, 0) < 0) tgc_log('E', "tgd", "cannot give the attempt back: this start counts as a failed one");
    modules_give_back();
    rescue_clear();
    set_last_boot(what);
}

/* Nothing ran: not an attempt, and no try of the modules. */
static int give_back(long attempts) {
    char p[TGC_PATH_MAX];
    statef(p, sizeof p, TG_FILE_ATTEMPTS);
    modules_give_back();
    return count_write(p, attempts);
}

static int g_lock_held;  /* another session holds session.lock: the screen is its, not ours to restore */

static int acquire_lock(void) {
    char p[TGC_PATH_MAX];
    runf(p, sizeof p, "session.lock");
    int fd = open(p, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    if (flock(fd, LOCK_EX | LOCK_NB) < 0) {
        g_lock_held = errno == EWOULDBLOCK;
        close(fd);
        return -1;
    }
    return fd;   /* held for the life of the session */
}

/* The supervisor pid in run/session, 0 when there is none yet or it does not parse. */
static pid_t session_supervisor(void) {
    char p[TGC_PATH_MAX], line[256];
    int pid = 0;
    runf(p, sizeof p, TG_FILE_SESSION);
    if (tgc_read(p, line, sizeof line) <= 0) return 0;
    return sscanf(line, "mode=%*s tgd=%d", &pid) == 1 && pid > 1 ? (pid_t)pid : 0;
}

#define MAX_AFTER 8
typedef struct { char id[MAX_AFTER][64]; int n; } after_t;

/* The console's apps for after a reload (contract files.launch_after: one id per line). */
static void take_after(after_t *a, const char *mode) {
    char prefix[TGC_PATH_MAX], paths[TG_REQUEST_MAX][TG_REQUEST_PATH], text[MAX_AFTER * 66];
    runf(prefix, sizeof prefix, TG_FILE_LAUNCH_AFTER);
    int n = tg_request_list(prefix, paths, TG_REQUEST_MAX);
    for (int i = 0; i < n; i++) {
        if (tg_request_take(paths[i], text, sizeof text) < 0) continue;
        char *save = NULL;
        for (char *id = strtok_r(text, "\n", &save); id; id = strtok_r(NULL, "\n", &save)) {
            if (!tgc_valid_token(id, sizeof a->id[0] - 1)) tgc_log('W', "tgd", "%s: ignoring an invalid app to start", mode);
            else if (a->n == MAX_AFTER) tgc_log('W', "tgd", "%s: too many apps to start after the reload", mode);
            else snprintf(a->id[a->n++], sizeof a->id[0], "%s", id);
        }
    }
}

/* to core.menu's requests, as a tap would start them */
static void hand_after(after_t *a, const char *mode) {
    char prefix[TGC_PATH_MAX], path[TG_REQUEST_PATH], line[sizeof a->id[0] + 1];
    runf(prefix, sizeof prefix, TG_FILE_LAUNCH);
    for (int i = 0; i < a->n; i++) {
        int len = snprintf(line, sizeof line, "%s\n", a->id[i]);
        if (tg_request_put(prefix, "tgd", line, (size_t)len, path, sizeof path) == 0)
            tgc_log('I', "tgd", "%s: starting %s after the reload", mode, a->id[i]);
        else tgc_log('E', "tgd", "%s: cannot hand %s to the menu: %s", mode, a->id[i], strerror(errno));
    }
    a->n = 0;
}

static void clear_run(void) {
    static const char *files[] = { TG_FILE_HEALTH, TG_FILE_BREADCRUMB, TG_FILE_CRASH, TG_FILE_SESSION,
                                   TG_FILE_RESTART_REQ, TG_FILE_RELOAD_REQ, TG_FILE_POWER_REQ, TG_FILE_GUI_HIDE,
                                   TG_FILE_GUI_HIDDEN, TG_FILE_UI_BUSY, TG_FILE_SCREENCAP_REQ, TG_FILE_SCREENCAP,
                                   TG_FILE_UI_PALETTE };
    char p[TGC_PATH_MAX];
    for (size_t i = 0; i < sizeof files / sizeof files[0]; i++) {
        runf(p, sizeof p, files[i]);
        unlink(p);
    }
    runf(p, sizeof p, TG_FILE_LAUNCH_AFTER);
    tg_request_drop(p);    /* handed on to a session that ended before its reload */
}

static void clear_child_files(void) {
    static const char *files[] = { TG_FILE_HEALTH, TG_FILE_BREADCRUMB, TG_FILE_CRASH, TG_FILE_UI_PALETTE };
    for (size_t i = 0; i < sizeof files / sizeof files[0]; i++) {
        char p[TGC_PATH_MAX];
        runf(p, sizeof p, files[i]);
        unlink(p);
    }
}

/* "mods/<id>/..." and a module's "modules/<id>/<version>/..." → id, "core/<n>.so" and the module core's <n>.so → core.<n>, loader → loader */
static void mod_of_path(const char *path, char *out, size_t n) {
#ifdef TG_FLAT
    /* by its name in /vendor (host/core/src/flat.ts, flatLibName) */
    const char *f = strstr(path, TG_FLAT_PREFIX);
    size_t l = f ? strcspn(f + strlen(TG_FLAT_PREFIX), ". ") : 0;
    if (!l) { snprintf(out, n, "unknown"); return; }
    f += strlen(TG_FLAT_PREFIX);
    if (!strncmp(f, "core_", 5)) snprintf(out, n, "core.%.*s", (int)l - 5, f + 5);
    else snprintf(out, n, "%.*s", (int)l, f);
#else
    char root[TGC_PATH_MAX];
    P(root, TGC_PATH_MODULES "/");
    const char *s = strncmp(path, root, strlen(root)) ? strstr(path, "/mods/") : path + strlen(root) - 6;
    if (s) {
        s += 6;
        const char *e = strchr(s, '/'), *lib = strrchr(s, '/');
        snprintf(out, n, "%.*s", e ? (int)(e - s) : (int)strlen(s), s);
        if (lib && !strcmp(out, TGC_MODULE_CORE)) snprintf(out, n, "core.%.*s", (int)strcspn(lib + 1, "."), lib + 1);
        return;
    }
    s = strstr(path, "/core/");
    if (s) {
        s += 6;
        const char *e = strstr(s, ".so");
        snprintf(out, n, "core.%.*s", e ? (int)(e - s) : (int)strlen(s), s);
        return;
    }
    if (strstr(path, TG_FILE_LOADER)) { snprintf(out, n, "loader"); return; }
    snprintf(out, n, "unknown");
#endif
}

/* Most likely culprit of a death: the module whose init was running, else the
 * library the crash address was in, else (no crash) the module that did not start. */
static void find_suspect(char *suspect, size_t n, char *detail, size_t dn) {
    char p[TGC_PATH_MAX], bc[512], buf[512];
    snprintf(suspect, n, "unknown");
    detail[0] = 0;
    runf(p, sizeof p, TG_FILE_BREADCRUMB);
    if (tgc_read(p, bc, sizeof bc) <= 0) bc[0] = 0;
    bc[strcspn(bc, "\n")] = 0;
    if (!strncmp(bc, "init ", 5)) {
        mod_of_path(bc + 5, suspect, n);
        snprintf(detail, dn, "died during init of %s", bc + 5);
        return;
    }
    runf(p, sizeof p, TG_FILE_CRASH);
    if (tgc_read(p, buf, sizeof buf) > 0) {
        buf[strcspn(buf, "\n")] = 0;
        char *lib = strstr(buf, "lib=");
        if (lib) {
            char path[400];
            snprintf(path, sizeof path, "%s", lib + 4);
            path[strcspn(path, " ")] = 0;
            mod_of_path(path, suspect, n);
        }
        snprintf(detail, dn, "%s", buf);
        return;
    }
    if (!strncmp(bc, "refused ", 8)) {
        mod_of_path(bc + 8, suspect, n);
        snprintf(detail, dn, "%s did not start (see the log)", bc + 8);
    }
}

void describe(int status, char *out, size_t n) {
    if (WIFSIGNALED(status)) snprintf(out, n, "killed by signal %d", WTERMSIG(status));
    else if (WIFEXITED(status)) snprintf(out, n, "exited with %d", WEXITSTATUS(status));
    else snprintf(out, n, "status 0x%x", status);
}

void record_crash(const char *why) {
    char suspect[64], detail[400], p[TGC_PATH_MAX], ts[32], line[700];
    find_suspect(suspect, sizeof suspect, detail, sizeof detail);
    tgc_iso_time(ts, sizeof ts, tgc_now_ms());
    snprintf(line, sizeof line, "%s %s; suspect=%s%s%s\n", ts, why, suspect, detail[0] ? "; " : "", detail);
    statef(p, sizeof p, TG_FILE_LAST_CRASH);
    tgc_write_str(p, line);
    tgc_log('E', "tgd", "dji_glasses %s; suspect=%s%s%s", why, suspect, detail[0] ? "; " : "", detail);
}

/* Age of a process in ms (/proc/<pid>/stat starttime against /proc/uptime);
 * -1 if unknown. */
long proc_age_ms(pid_t pid) {
    char p[64], st[1024], up[64];
    snprintf(p, sizeof p, "/proc/%d/stat", (int)pid);
    if (tgc_read(p, st, sizeof st) <= 0 || tgc_read("/proc/uptime", up, sizeof up) <= 0) return -1;
    char *f = strrchr(st, ')');              /* comm may contain spaces */
    if (!f) return -1;
    /* after ")": field 3 (state) ... field 22 (starttime) = token 19 */
    char *save = NULL, *tok = strtok_r(f + 1, " ", &save);
    for (int i = 0; tok && i < 19; i++) tok = strtok_r(NULL, " ", &save);
    long hz = sysconf(_SC_CLK_TCK);
    if (!tok || hz <= 0) return -1;
    double start_s = (double)strtoull(tok, NULL, 10) / (double)hz;
    double age = atof(up) - start_s;
    return age < 0 ? 0 : (long)(age * 1000);
}

/* Never stop a dji_glasses in the first seconds of its start. The unit once
 * panicked (hung TEE calls) ~2 min after a stock UI was SIGKILLed 1.5 s into
 * its start (docs/safety.md, Known gaps); a UI that has settled has been stopped many times
 * without trouble. At boot the stock UI is older than this already. */
void let_ui_settle(long age, const char *who) {
    if (age < 0 || age >= UI_SETTLE_MS) return;
    tgc_log('I', "tgd", "%s started %ld ms ago; waiting %ld ms before stopping it", who, age,
            (long)UI_SETTLE_MS - age);
    tgc_sleep_ms((int)(UI_SETTLE_MS - age));
}

long tgd_ui_settle_ms(void) { return UI_SETTLE_MS; }

int stop_requested(void) {
    char p[TGC_PATH_MAX];
    runf(p, sizeof p, TG_FILE_STOP_REQ);
    return g_term || g_hangup || tgc_exists(p);
}

static pid_t g_left[16];   /* killed and not collected yet, 0 for a free place */

/* A program of ours that ends by itself, or with the apps (stop_apps). */
void left_running(pid_t pid) {
    for (size_t i = 0; i < sizeof g_left / sizeof *g_left; i++) if (!g_left[i]) { g_left[i] = pid; return; }
}

void reap_left(void) {
    for (size_t i = 0; i < sizeof g_left / sizeof *g_left; i++) {
        if (!g_left[i] || waitpid(g_left[i], NULL, WNOHANG) == 0) continue;
        tgc_log('I', "tgd", "pid %d has ended", (int)g_left[i]);
        g_left[i] = 0;
    }
}

int64_t kill_deadline(void) {
#ifdef TG_HOST
    return tgc_mono_ms() + tmo("TG_TEST_KILL_WAIT_MS", KILL_WAIT_MS);
#else
    return tgc_mono_ms() + KILL_WAIT_MS;
#endif
}

void collect_by(pid_t child, const char *who, int64_t deadline) {
    while (waitpid(child, NULL, WNOHANG) == 0) {
        if (tgc_mono_ms() >= deadline) {
            tgc_log('E', "tgd", "%s (pid %d) does not end, not even by SIGKILL; going on without it", who, (int)child);
            for (size_t i = 0; i < sizeof g_left / sizeof *g_left; i++)
                if (!g_left[i]) { g_left[i] = child; break; }
            return;
        }
        tgc_sleep_ms(50);
    }
}

void kill_child(pid_t child, const char *who) {
    if (child <= 0) return;
    kill(child, SIGTERM);
    for (int t = 0; t < 3000; t += 100) {
        if (waitpid(child, NULL, WNOHANG) != 0) return;
        tgc_sleep_ms(100);
    }
    kill(child, SIGKILL);
    collect_by(child, who, kill_deadline());
}

/* Apps the menu started (PC Display's bridge, the settings app) run detached
 * from the UI, in a session of their own, so stopping the UI leaves them
 * running. Stop them first, while the UI they return to still exists: a
 * bridge that outlived its session kept the display planes and the buttons, and the next UI (modded or stock) stayed dark. Everything
 * running from the install area counts, except tgd and the core processes (stopped on
 * its own). Bounded: SIGTERM, up to 3 s, then SIGKILL. */
#define MAX_APPS 32
/* A service's own stop takes 3.5 s at most (os/plugins/network). */
#define SERVICES_WAIT_MS 4000
/* Exited, waiting for its parent (init) to reap it. */
static int is_zombie(pid_t pid) {
    char p[64], st[256];
    snprintf(p, sizeof p, "/proc/%d/stat", (int)pid);
    if (tgc_read(p, st, sizeof st) <= 0) return 1;
    const char *c = strrchr(st, ')');
    return c && c[1] == ' ' && (c[2] == 'Z' || c[2] == 'X');
}
/* The name of a program of the install, NULL for any other. */
static const char *own_program(const char *exe) {
    char root[TGC_PATH_MAX];
#ifdef TG_FLAT
    P(root, TG_FLAT_PREFIX);
    return strncmp(exe, root, strlen(root)) ? NULL : exe + strlen(root);
#else
    P(root, TG_PATH_VENDOR_ROOT "/");
    int ours = !strncmp(exe, root, strlen(root));
    P(root, TGC_PATH_MODULES "/");
    return ours || !strncmp(exe, root, strlen(root)) ? strrchr(exe, '/') + 1 : NULL;
#endif
}
void stop_apps(void) {
    pid_t pids[MAX_APPS];
    int n = 0;
    DIR *d = opendir("/proc");
    if (!d) return;
    struct dirent *e;
    while ((e = readdir(d)) && n < MAX_APPS) {
        if (e->d_name[0] < '1' || e->d_name[0] > '9') continue;
        pid_t pid = (pid_t)atoi(e->d_name);
        if (pid == getpid()) continue;
        char p[64], exe[TGC_PATH_MAX];
        snprintf(p, sizeof p, "/proc/%d/exe", (int)pid);
        ssize_t k = readlink(p, exe, sizeof exe - 1);
        if (k <= 0) continue;
        exe[k] = 0;
        const char *base = own_program(exe);
        if (!base) continue;
        /* tg-usbd belongs to init and outlives sessions: restarting it unbinds USB (usb.c) */
        if (!strncmp(base, "tgd", 3) || cores_is_core(base) || !strcmp(base, strrchr("/" TG_FILE_USBD, '/') + 1)) continue;
        tgc_log('I', "tgd", "stopping %s (pid %d), started from the menu", base, (int)pid);
        kill(pid, SIGTERM);
        pids[n++] = pid;
    }
    closedir(d);
    for (int t = 0; n > 0; t += 100) {
        int alive = 0;
        for (int i = 0; i < n; i++) {
            if (pids[i] <= 0) continue;
            if (kill(pids[i], 0) == 0 && !is_zombie(pids[i])) alive++;
            else pids[i] = 0;
        }
        if (!alive) break;
        if (t >= 3000) {
            for (int i = 0; i < n; i++)
                if (pids[i] > 0) {
                    tgc_log('W', "tgd", "pid %d ignored SIGTERM; killing it", (int)pids[i]);
                    kill(pids[i], SIGKILL);
                }
            break;
        }
        tgc_sleep_ms(100);
    }
}

/* After the core had to be killed. Its services notice that and give back what they hold by
 * themselves; one that hangs would run on until the next start of the core. */
void stop_services(void) {
    const char *service = strrchr("/" TG_FILE_CORE_PLUGINS, '/') + 1;
#ifdef TG_HOST
    long wait = tmo("TG_TEST_SERVICES_MS", SERVICES_WAIT_MS);
#else
    long wait = SERVICES_WAIT_MS;
#endif
    for (int64_t end = tgc_mono_ms() + wait;; tgc_sleep_ms(100)) {
        int late = tgc_mono_ms() >= end, running = 0;
        DIR *d = opendir("/proc");
        if (!d) return;
        struct dirent *e;
        while ((e = readdir(d))) {
            pid_t pid = (pid_t)atoi(e->d_name);
            char p[64], exe[TGC_PATH_MAX];
            if (pid <= 0) continue;
            snprintf(p, sizeof p, "/proc/%d/exe", (int)pid);
            ssize_t k = readlink(p, exe, sizeof exe - 1);
            if (k <= 0) continue;
            exe[k] = 0;
            const char *base = own_program(exe);
            if (!base || strcmp(base, service)) continue;
            running++;
            if (!late) continue;
            tgc_log('W', "tgd", "a service (pid %d) outlived the core, killed", (int)pid);
            kill(pid, SIGKILL);
        }
        closedir(d);
        if (!running || late) return;
    }
}

void restore_stock(const char *why) {
    tgc_log('W', "tgd", "starting the stock UI (%s)", why);
    usb_card_apply(0);
    plat_service(TG_INIT_UI_SERVICE, 1);
    radioback_start();
}

#ifndef TG_HOST
/* Kill any dji_glasses still running after init stopped its service. 0: there was none */
static int kill_leftover_ui(void) {
    int left = 0;
    DIR *d = opendir("/proc");
    if (!d) return -1;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (e->d_name[0] < '1' || e->d_name[0] > '9') continue;
        char p[64], cmd[256];
        snprintf(p, sizeof p, "/proc/%s/cmdline", e->d_name);
        if (tgc_read(p, cmd, sizeof cmd) <= 0) continue;
        if (!strcmp(cmd, TG_PATH_UI_BINARY) || !strcmp(cmd, "dji_glasses")) {
            pid_t pid = (pid_t)atoi(e->d_name);
            tgc_log('W', "tgd", "leftover dji_glasses pid %d, terminating", (int)pid);
            kill(pid, SIGTERM);
            left++;
        }
    }
    closedir(d);
    return left;
}
#endif

/* Age of the running stock UI in ms, -1 if none or unknown. who: its process id if not NULL, -1 if none (host builds: 0) */
static long stock_ui_age_ms(pid_t *who) {
    if (who) *who = -1;
#ifdef TG_HOST
    if (who) *who = 0;
    char p[TGC_PATH_MAX];
    const char *v = getenv("TG_TEST_STOCK_AGE_MS");
    return tgc_read_long(tgc_path(p, sizeof p, "/stock_age"), v ? atol(v) : -1);
#else
    long age = -1;
    DIR *d = opendir("/proc");
    if (!d) return -1;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (e->d_name[0] < '1' || e->d_name[0] > '9') continue;
        char p[64], cmd[256];
        snprintf(p, sizeof p, "/proc/%s/cmdline", e->d_name);
        if (tgc_read(p, cmd, sizeof cmd) <= 0) continue;
        if (!strcmp(cmd, TG_PATH_UI_BINARY)) {
            long a = proc_age_ms((pid_t)atoi(e->d_name));
            if (a >= 0 && (age < 0 || a < age)) {
                age = a;
                if (who) *who = (pid_t)atoi(e->d_name);
            }
        }
    }
    closedir(d);
    return age;
#endif
}

/* Back beside the start. A device that ended may have been Back's: then the usual look, whole, before anything else */
static int back_used(void) {
    const int used = plat_key_watch_used();
    if (used >= 0) return used;
    tgc_log('W', "tgd", "boot: a key device ended: looking for Back for %ld ms", (long)BYPASS_POLL_MS);
    plat_key_watch_end();
    return plat_key_bypass(TG_BYPASS_KEY_CODE, BYPASS_POLL_MS, 0) != 0;
}

/* Was Back tapped since power-on, or is it held now? The look for its events sees only what comes while it looks, and DJI's protection may
 * refuse this count: so it is asked again once that is off (`last`, the only one that can see a held key). Only for the start at power-on:
 * later the count holds the presses of every day.
 *
 * The number counts edges, not presses: a press and its release are two, and the driver takes the line before it waits for bounces, so
 * these may count too. In 7 starts on record it was still 0 at 17 s. From 6 on: three taps, and one press by chance is none, also with
 * three bounces.
 *
 * It must never go round: a line that reports by itself, or a stuck key, would open the menu at every power-on. BACK_NOTE has the number
 * that acted last and how many starts in a row did, written before anything of it runs. The same number again does nothing, nor does
 * any number after 3 starts in a row; a start without Back takes the note away. */
#define BACK_COUNTS_S 60
#define BACK_FROM 6
#define BACK_HELD 1
#define BACK_IN_A_ROW 3
#define BACK_NOTE "back_count"          /* in state/: the number * 10 + starts in a row */
static int back_since_power_on(const char *when, int last) {
    char p[TGC_PATH_MAX], dir[TGC_PATH_MAX], up[32] = "";
    if (tgc_read(tgc_path(p, sizeof p, "/proc/uptime"), up, sizeof up) <= 0 || atol(up) >= BACK_COUNTS_S) {
        tgc_log('I', "tgd", "boot: Back's count not used %s: %ld s after power-on", when, atol(up));
        return 0;
    }
    const long n = plat_back_count();
    if (n < 0) tgc_log('W', "tgd", "boot: Back's count cannot be read %s", when);
    else tgc_log('I', "tgd", "boot: Back's count %s: %ld", when, n);
    const long now = n >= BACK_FROM ? n : last && plat_key_bypass(TG_BYPASS_KEY_CODE, 0, 0) ? BACK_HELD : 0;
    statef(p, sizeof p, BACK_NOTE);
    P(dir, TG_PATH_STATE);
    if (!now) {
        /* one that stays only makes the count act less often */
        if (last && tgc_exists(p) && (unlink(p) < 0 || tgc_fsync_dir(dir) < 0)) tgc_log('W', "tgd", "boot: cannot remove %s: %s", BACK_NOTE, strerror(errno));
        return 0;
    }
    const long before = tgc_exists(p) ? tgc_read_long(p, -1) : 0;
    if (before < 0 || before / 10 == now || before % 10 >= BACK_IN_A_ROW) {
        tgc_log('W', "tgd", "boot: Back's count %ld does nothing: the start before had %s", now, before / 10 == now ? "the same" : "one too, and those before it");
        return 0;
    }
    const long note = now * 10 + before % 10 + 1;
    if (tgc_write_long(p, note) < 0 || tgc_fsync_dir(dir) < 0 || tgc_read_long(p, -1) != note) {
        tgc_log('E', "tgd", "boot: Back's count does nothing: it cannot be noted");
        return 0;
    }
    return 1;
}

/* Stop the stock UI for the modded one. -1 when there is none to take over from. 1 (stock UI
 * untouched) when a stop is requested while it settles: a host that starts and then stops right
 * away (the app's Stop while the mods are starting) must not get the stock UI stopped, a modded UI
 * started and, after that one has settled too, the stock UI back (half a minute of a dark or
 * changing screen). settle: how old it must be, in ms. keys_until: 0, or 3 (stock UI untouched) if Back is used before the
 * stop, which does not come before this time. held: or before this many looks in a row could read which keys are down.
 * count: 3 also if Back was tapped since power-on, or is held */
static int stop_stock(long settle, int64_t keys_until, int held, int count) {
    char st[32];
    long age = stock_ui_age_ms(NULL);
#ifdef TG_LIMIT_STOCK_UI_WAIT_S
    for (long t = 0; age < 0; t += 200) {
        if (stop_requested()) return 1;
        if (t >= STOCK_UI_WAIT_MS) return -1;
        tgc_sleep_ms(200);
        age = stock_ui_age_ms(NULL);
    }
#endif
    if (age >= 0 && age < settle) {
        tgc_log('I', "tgd", "the stock UI started %ld ms ago; waiting %ld ms before stopping it", age,
                settle - age);
        for (long t = age; t < settle; t += 100) {
            if (stop_requested()) return 1;
            if (keys_until && back_used()) return 3;
            tgc_sleep_ms(100);
        }
    }
    /* younger than usual: only when it is ready */
    int64_t ready = -1;
    for (pid_t ui; settle < UI_SETTLE_MS && (age = stock_ui_age_ms(&ui)) >= 0 && age < UI_SETTLE_MS; tgc_sleep_ms(100)) {
        const int64_t now = tgc_mono_ms();
        if (!plat_ui_ready(ui)) ready = -1;
        else if (ready < 0) ready = now;
        else if (now - ready >= FAST_SECURE_MS) {
            tgc_log('I', "tgd", "the stock UI is ready, %ld ms old", age);
            break;
        }
        if (stop_requested()) return 1;
        if (keys_until && back_used()) return 3;
    }
    for (int looks = 0;; tgc_sleep_ms(50)) {
        if (stop_requested()) return 1;
        if (!keys_until) break;
        if (back_used()) return 3;
        if (tgc_mono_ms() >= keys_until) break;
        looks = plat_key_watch_reads() ? looks + 1 : 0;
        if (held && looks >= held) break;
    }
    /* the last thing before the stop, with DJI's protection off: a key held since before the kernel gave neither an event nor a report */
    if (count && back_since_power_on("before the stop", 1)) return 3;
    int64_t from = tgc_mono_ms();
    plat_service(TG_INIT_UI_SERVICE, 0);
    int gone = 0;
    for (int t = 0; t < TG_LIMIT_STOP_TIMEOUT_MS; t += 100) {
        plat_service_state(TG_INIT_UI_SERVICE, st, sizeof st);
        if (strcmp(st, "running") && strcmp(st, "stopping")) { gone = 1; break; }
        tgc_sleep_ms(100);
    }
#ifndef TG_HOST
    /* init says "stopped" only after it has collected the process, so its files and memory are free by then */
    const int left = kill_leftover_ui();
    if (left || !gone || !fast_pause_off()) tgc_sleep_ms(500);
#else
    (void)gone;
#endif
    tgc_log('I', "tgd", "the stock UI is stopped after %lld ms", (long long)(tgc_mono_ms() - from));
    return 0;
}

pid_t spawn_ui(const char *preload, int expected) {
    char ui[TGC_PATH_MAX], exp[16];
    tgc_path(ui, sizeof ui, TG_PATH_UI_BINARY);
    snprintf(exp, sizeof exp, "%d", expected);
    pid_t pid = fork();
    if (pid != 0) return pid;
    /* child: only async-signal-safe-ish calls until exec */
    signal(SIGTERM, SIG_DFL);
    setenv("LD_PRELOAD", preload, 1);
    setenv("TG_EXPECT", exp, 1);
#ifdef TG_FLAT
    setenv("TG_CURRENT_DIR", TG_PATH_CURRENT, 1);   /* for mods built against an SDK that has it elsewhere */
#endif
    execl(ui, "dji_glasses", "-g", "-f", (char *)NULL);
    _exit(127);
}

void write_session(const char *mode, pid_t ui, int healthy, const char *real, int partial) {
    char p[TGC_PATH_MAX], line[256];
    runf(p, sizeof p, TG_FILE_SESSION);
    snprintf(line, sizeof line, TGC_SESSION_FMT "%s\n", mode, (int)getpid(), (int)ui, (long long)tgc_now_ms(), healthy,
             strrchr(real, '/') + 1, TG_BUILD_VERSION, partial ? " partial=1" : "");
    tgc_write_str(p, line);
}

/* A power request of a host or the console (tgc_power_request); removed by this. */
int take_power_request(void) {
    char p[TGC_PATH_MAX], action[16] = "";
    runf(p, sizeof p, TG_FILE_POWER_REQ);
    long n = tgc_read(p, action, sizeof action);
    if (n < 0) return POWER_NONE;
    unlink(p);
    if (n > 0 && !strcmp(action, "reboot\n")) return POWER_REBOOT;
    if (n > 0 && !strcmp(action, "off\n")) return POWER_OFF;
    if (n > 0) tgc_log('W', "tgd", "ignoring invalid power request");
    return POWER_NONE;
}

int tgd_session_healthy(const char *dir) {
    char p[TGC_PATH_MAX], line[256], field[128];
    int supervisor, ui;
    runf(p, sizeof p, TG_FILE_SESSION);
    snprintf(field, sizeof field, " healthy=1 dir=%s", dir);
    const char *f = tgc_read(p, line, sizeof line) > 0 ? strstr(line, field) : NULL;
    char after = f ? f[strlen(field)] : 0;   /* the dir ends there: later fields may follow */
    return tgc_session_running() && f && !strstr(line, " partial=1") && (after == ' ' || after == '\n') &&
           sscanf(line, "mode=%*s tgd=%d ui=%d", &supervisor, &ui) == 2 && supervisor > 1 && ui > 1 &&
           !is_zombie(supervisor) && !is_zombie(ui);
}

static long field(const char *s, const char *key) {
    char k[32];
    snprintf(k, sizeof k, "%s=", key);
    const char *f = strstr(s, k);
    return f ? strtol(f + strlen(k), NULL, 10) : -1;
}

/* Loader report: "pid=<n> loaded=<n> expected=<n> frames=<n> t=<s>" */
int is_healthy(pid_t child, int expected, char *report, size_t n) {
    char p[TGC_PATH_MAX];
    runf(p, sizeof p, TG_FILE_HEALTH);
    if (tgc_read(p, report, n) <= 0) { snprintf(report, n, "no report from the loader"); return 0; }
    report[strcspn(report, "\n")] = 0;
    return field(report, "pid") == child && field(report, "loaded") == expected &&
           field(report, "expected") == expected;
}

int ui_draws(pid_t child, int expected, char *report, size_t n) {
    return is_healthy(child, expected, report, n) && field(report, "frames") > 0;
}

/* The UI runs: every module is initialised (core.menu takes launch requests) and it draws. */
static int ui_running(pid_t child, int expected) {
    char report[300];
    return ui_draws(child, expected, report, sizeof report);
}

static int daemonize(void) {
    int fds[2];
    if (pipe(fds) < 0) return -1;
    pid_t pid = fork();
    if (pid < 0) return -1;
    if (pid > 0) {
        char c;
        close(fds[1]);
        ssize_t r = read(fds[0], &c, 1);   /* wait until the child left our session */
        if (r != 1 || c != 'x') _exit(1);
        printf("started (pid %d)\n", (int)pid);
        fflush(stdout);
        _exit(0);
    }
    close(fds[0]);
    if (setsid() < 0) _exit(1);
    ssize_t w = write(fds[1], "x", 1);
    if (w != 1) _exit(1);
    close(fds[1]);
    int nul = open("/dev/null", O_RDWR);
    if (nul >= 0) { dup2(nul, 0); dup2(nul, 1); dup2(nul, 2); if (nul > 2) close(nul); }
    return 0;
}

/* The new version's tgd is another program than this one: a switch hands the session over to it
 * (it starts the new version itself) instead of running the new version under this tgd. */
static int tgd_changes(const char *version_dir) {
    char next[PATH_MAX], a[65], b[65];
    snprintf(next, sizeof next, "%s/%s", version_dir, TG_FILE_TGD);
    return tgc_sha256_file("/proc/self/exe", a, NULL) == 0 && tgc_sha256_file(next, b, NULL) == 0 && strcmp(a, b);
}

/* What of the version goes into the UI: all of it, or for rescue what the menu and the health check need. */
static int loads(int rescue, const char *lib) {
    if (!rescue || !strcmp(lib, IDX_LOADER)) return 1;
    return !strcmp(lib, TG_FILE_CORE_DISPLAY);
}

/* LD_PRELOAD and the module count from the resolved current version dir (so an install
 * during the session doesn't change what a respawn loads), and the core processes of that version. */
static char *load_version(const idx_t *x, int rescue, int *expected, tgd_cores *cores, char *real, int *pin) {
    char cur[TGC_PATH_MAX];
    tgc_path(cur, sizeof cur, TG_PATH_CURRENT);
    if (!realpath(cur, real)) return NULL;
#ifndef TG_FLAT
    char dir[96];
    idx_dirname(x, dir, sizeof dir);
    if (strcmp(dir, strrchr(real, '/') + 1)) return NULL;
#endif
    size_t cap = (size_t)x->npreload * (TGC_PATH_MAX + 1) + 1;
    char *preload = calloc(1, cap);
    if (!preload) return NULL;
    char index[PATH_MAX];
    if (snprintf(index, sizeof index, "%s/%s", real, TG_FILE_INDEX) >= (int)sizeof index ||
        (*pin = open(index, O_RDONLY | O_CLOEXEC | O_NOFOLLOW)) < 0) { free(preload); return NULL; }
    *expected = -1;                 /* the loader is no module */
    for (int i = 0; i < x->npreload; i++) {
        if (!loads(rescue, x->preload[i])) continue;
        size_t l = strlen(preload);
        ++*expected;
#ifdef TG_FLAT
        char lib[TGC_PATH_MAX];
        snprintf(preload + l, cap - l, "%s%s", i ? ":" : "", P(lib, x->preload[i]));
#else
        char lib[TGC_PATH_MAX];
        /* for rescue the version's own: a module's may be why it is needed */
        if (!rescue && modules_path(x->preload[i], lib, sizeof lib)) snprintf(preload + l, cap - l, "%s%s", i ? ":" : "", lib);
        else snprintf(preload + l, cap - l, "%s%s/%s", i ? ":" : "", real, x->preload[i]);
#endif
    }
    cores_setup(cores, real, x);
    return preload;
}

static int g_ui_taken;   /* the stock UI was stopped for a modded one */

/* Our UI does not run any more: DJI's comes back, at once. While its recorder is still changed it has
 * core.display with it, for a bar that says so (rescue.c rescue_word); whatever fails there, it is plain. `failed`: this start
 * was still to be proven; counted once DJI's UI is on its way, as without the bar. */
static void fall_back(const char *why, const char *failed, tgd_cores *cores) {
#ifndef TG_FLAT
    char err[300], real[PATH_MAX], *preload = NULL;
    int expected = 0, pin = -1;
    tgd_cores none;
    idx_t x;
    if (rescue_owed()) {
        tgc_log('W', "tgd", "DJI's recorder is still changed: switch the goggles off and on before flying with a DJI aircraft");
        if (tgd_load_current(&x, err, sizeof err) == 0) {
            if (rescue_installed(&x)) preload = load_version(&x, 1, &expected, &none, real, &pin);
            idx_free(&x);
        }
    }
    clear_child_files();
    pid_t ui = preload ? spawn_ui(preload, expected) : -1;
    if (ui > 0) {
        int64_t since = tgc_mono_ms();
        tgc_log('W', "tgd", "DJI's UI with core.display only (%s)", why);
        if (failed) boot_failed(failed);
        if (cores_finish(cores)) stop_services();
        radioback_start();
        rescue_word(ui, since, expected, real);
    } else {
        restore_stock(why);
        if (failed) boot_failed(failed);
    }
    if (preload) close(pin);
    free(preload);
#else
    (void)cores;
    restore_stock(why);
    if (failed) boot_failed(failed);
#endif
}

/* Back was used after the first look of a start with start_keys or start_held, before DJI's UI is stopped: the rescue menu, as
 * in the first look. 0: DJI's UI stays, because Back is still in use some seconds later (not with start_held), or there is no
 * rescue */
static int back_late(char **preload, int *expected, char *real, int *pin) {
    char err[300];
    idx_t x;
    tgd_cores none;
    if (tgd_load_current(&x, err, sizeof err) < 0) {
        tgc_log('E', "tgd", "boot: index: %s", err);
        return 0;
    }
    int ok = rescue_installed(&x) && (fast_held() || plat_key_bypass(TG_BYPASS_KEY_CODE, FAST_KEYS_MS, TG_LIMIT_BYPASS_STILL_MS) < 2) && rescue_enter(&x);
    if (ok) {
        int new_expected = 0, new_pin = -1;
        char *menu = load_version(&x, 1, &new_expected, &none, real, &new_pin);
        ok = menu != NULL;
        if (menu) {
            close(*pin);
            free(*preload);
            *preload = menu;
            *expected = new_expected;
            *pin = new_pin;
        } else {
            tgc_log('E', "tgd", "boot: Back: the rescue menu cannot be loaded");
            if (rescue_clear() < 0) tgc_log('E', "tgd", "boot: this rescue counts as not answered");
        }
    }
    idx_free(&x);
    if (ok) tgc_log('I', "tgd", "boot: Back used before the stop, rescue");
    return ok;
}

#ifndef TG_FLAT
/* run/ on flash, /data full and nothing kept back (state/spare): no report could be written there, and the best start would
 * count as a failed one. Our old log goes first: DJI's UI alone cannot tell anybody what is wrong. 0, or the first errno */
static int run_refuses(int rescue) {
    static char some[128 << 10];    /* reports, requests and locks: a block each. Not const: zeros would lie in the file */
    const size_t need = rescue ? 16 << 10 : sizeof some;    /* the rescue menu starts nothing besides */
    char p[TGC_PATH_MAX], log[TGC_PATH_MAX];
    runf(p, sizeof p, "room");
    int err = tgc_write_atomic(p, some, need, 0600) == 0 ? 0 : errno;
    if (tgc_is_full(err)) {
        tgc_join(log, sizeof log, TG_PATH_LOG, TG_FILE_LOG ".1");
        if (unlink(log) == 0 && tgc_write_atomic(p, some, need, 0600) == 0) err = 0;
    }
    unlink(p);
    return err;
}
#endif

static int session(int boot, int detach, int handover, int rescue_try) {
    const char *mode = boot ? "boot" : "start";
    char p[TGC_PATH_MAX], err[300];

    int admission = tgd_lock_vendor(LOCK_SH | (boot ? LOCK_NB : 0));
    if (boot && admission < 0) { tgc_log('W', "tgd", "boot: install lock unavailable, leaving stock UI"); return 0; }
    if (admission < 0) return tgd_fail("cannot lock /vendor for session admission: %s", strerror(errno));
    signal(SIGTERM, on_term);
    signal(SIGINT, on_term);
    if (signal(SIGHUP, on_hangup) == SIG_IGN) signal(SIGHUP, SIG_IGN);    /* nohup */
    hold_hangup(0);
    signal(SIGPIPE, SIG_IGN);

    /* Every early exit decides what the *next* boot finds: the trigger files
     * were consumed by this boot's upgrade_test, so "leave it" is not an
     * option. Boot start retries when the boot was not ours or failed early;
     * it stops when boot start is off or the ladder is used up. */
    if (boot) {
        /* the domain proves init's handoff; the uptime is what the bypass-key
         * instruction (tap BACK until ...) has to cover */
        char ctx[128] = "", up[32] = "?";
        plat_self_context(ctx, sizeof ctx);
        int fd = open("/proc/uptime", O_RDONLY | O_CLOEXEC);
        if (fd >= 0) {
            ssize_t r = read(fd, up, sizeof up - 1);
            close(fd);
            up[r > 0 ? r : 0] = 0;
            up[strcspn(up, " \n")] = 0;
            if (!up[0]) snprintf(up, sizeof up, "?");
        }
        tgc_log('I', "tgd", "boot: started in %s, %s s after power-on", ctx[0] ? ctx : "unknown domain", up);
    }
    statef(p, sizeof p, TG_FILE_DISABLED);
    int kill_switch = tgc_exists(p);
    if (kill_switch) {
        tgc_log('I', "tgd", "%s: kill switch on, stock UI", mode);
        if (boot && boot_trigger_remove() < 0)
            tgc_log('W', "tgd", "could not remove the boot trigger");
        if (!detach && !boot) return tgd_fail("kill switch is on (tgd safe off)");
        if (detach) { puts("not started: kill switch is on (tgd safe off)"); fflush(stdout); }
        return 0;
    }
    statef(p, sizeof p, TG_FILE_ARMED);
    int armed = tgc_exists(p);
    if (boot && !armed) {
        boot_trigger_remove();
        return 0;
    }
    /* The trigger this boot ran on is gone (the stock reader deleted it before running it):
     * plant the next one at once, before anything that takes time, so a boot that ends early
     * (switched on again from a charger boot) cannot lose it. The exits below that end boot
     * start (firmware change, the attempt ladder) remove it again. */
    if (boot) boot_trigger_ensure();
    if (boot) {
        char why[200];
        if (boot_mode_skip(why, sizeof why)) {
            char line[220];
            tgc_log('I', "tgd", "boot: %s, stock UI", why);
            snprintf(line, sizeof line, "skipped: %s", why);
            set_last_boot(line);
            boot_trigger_ensure();     /* this boot is not ours, the next may be */
            return 0;
        }
    }

    idx_t x;
    if (tgd_load_current(&x, err, sizeof err) < 0) {
        tgc_log('E', "tgd", "%s: index: %s", mode, err);
        return boot ? 0 : tgd_fail("index: %s", err);
    }
    if (boot && !x.rc[0]) {
        idx_free(&x);
        tgc_log('I', "tgd", "boot: current version has no boot rc, leaving stock UI");
        if (!tgd_is_ram() && tgd_arm(0, err, sizeof err) < 0) tgc_log('W', "tgd", "boot: %s", err);
        return 0;
    }
    /* the same tree every time: create what is missing, fix modes and labels */
    int tr = tgd_tree_ensure(&x, err, sizeof err);
#ifdef TG_FLAT
    if (tr == TREE_OWED) tr = -1;       /* no run/ in RAM there that could still take them */
#endif
    if (tr < 0) {
        tgc_log('E', "tgd", "%s: %s, stock UI", mode, err);
        idx_free(&x);
        return boot ? 0 : tgd_fail("%s", err);
    }
    if (tr > 0) tgc_log('W', "tgd", "%s: %s", mode, err);
    int lock = acquire_lock();
    if (lock < 0) {
        idx_free(&x);
        if (boot) boot_trigger_ensure();    /* a manual session holds it, retry next boot */
        if (detach) {                       /* dji_services' channel runs every command twice */
            pid_t running = session_supervisor();
            if (running) printf("already running (pid %d)\n", (int)running);
            else printf("already running\n");
            fflush(stdout);
            tgc_log('I', "tgd", "start: a session is already running");
            return 0;
        }
        return boot ? 0 : tgd_fail("a session is already running");
    }
    runf(p, sizeof p, TG_FILE_SESSION);
    if (unlink(p) < 0 && errno != ENOENT) return tgd_fail("cannot clear the previous session report");
    /* A stop request from before the lock was ours is stale (not in a handover: that one came
     * during the switch); from here on one is for this session, also while it still decides or
     * waits for the stock UI (clear_run keeps it). */
    runf(p, sizeof p, TG_FILE_STOP_REQ);
    if (!handover) unlink(p);
    runf(p, sizeof p, TG_FILE_POWER_REQ);
    unlink(p);

    long boot_attempts = -1;   /* boot: the count before this attempt; -1 for a rescue */
    int rescue = rescue_try;
    int64_t keys_until = 0;     /* Back counts until the stop, and at least until then */
    int held = 0;               /* looks that are enough instead of that time (start_held) */
    const char *rescue_why = RESCUE_WHY_ASKED;
    if (rescue_try) {
        if (!rescue_installed(&x)) return tgd_fail("this version has no rescue menu");
        if (rescue_drop_want() < 0) return tgd_fail("cannot remove the receiver request");
    }
    if (boot) {
        char b_now[300], b_inst[300];
        tgd_build_id(b_now, sizeof b_now);
        statef(p, sizeof p, TG_FILE_BUILD);
        if (tgc_read(p, b_inst, sizeof b_inst) <= 0) b_inst[0] = 0;
        b_inst[strcspn(b_inst, "\n")] = 0;
        if (strcmp(b_now, b_inst)) {
            tgc_log('W', "tgd", "boot: firmware build changed since install (%s -> %s), stock UI", b_inst, b_now);
            set_last_boot("skipped: firmware build changed since install");
            boot_trigger_remove();
            idx_free(&x);
            close(lock);
            return 0;
        }

        modules_look(&x);
        /* still used some seconds later: as before rescue existed, nothing of ours runs. Not with start_held */
        const int holds = fast_held();
        int fast = 0;
        long look = BYPASS_POLL_MS;
        statef(p, sizeof p, TG_FILE_ATTEMPTS);
        if (look > FAST_KEYS_MS) {
            char note[TGC_PATH_MAX];
            statef(note, sizeof note, FAST_NOTE);
            fast = tgc_read_long(p, -1) == 0 && !modules_failed() && fast_keys(note, UI_SETTLE_MS);
            if (fast || holds) keys_until = tgc_mono_ms() + FAST_KEYS_LEAST_MS;
        }
        if (keys_until && !plat_key_watch(TG_BYPASS_KEY_CODE)) {
            tgc_log('W', "tgd", "boot: no key device opens beside the start: the usual look for Back");
            plat_key_watch_end();
            keys_until = 0;
        }
        if (keys_until && fast) {
            held = holds ? FAST_HELD_LOOKS : 0;
            look = held ? 0 : FAST_KEYS_MS;
            tgc_log('I', "tgd", "boot: looking for Back for %ld ms, then beside the rest until the stop", look);
        }
        int back = plat_key_bypass(TG_BYPASS_KEY_CODE, look, rescue_installed(&x) && !holds ? TG_LIMIT_BYPASS_STILL_MS : 0);
        if (!back) back = back_since_power_on("at the look", 0);
        long attempts = tgc_read_long(p, TG_LIMIT_BOOT_ATTEMPTS_MAX);   /* unreadable = used up */
        int used_up = attempts < 0 || attempts >= TG_LIMIT_BOOT_ATTEMPTS_MAX;
        int asked = rescue_asked();       /* taken away in any case */
        if (back < 2 && (back || used_up || asked || modules_used_up()) && rescue_enter(&x)) {
            rescue = 1;
            rescue_why = back ? RESCUE_WHY_BACK : used_up || modules_used_up() ? RESCUE_WHY_FAILED : RESCUE_WHY_ASKED;
        } else if (back) {
            tgc_log('I', "tgd", "boot: bypass key used, stock UI");
            set_last_boot("bypassed: BACK at power-on");
            boot_trigger_ensure();    /* one boot only: the next one starts us */
            idx_free(&x);
            close(lock);
            return 0;
        } else if (used_up) {
            tgc_log('W', "tgd", "boot: %ld starts without a healthy UI, boot start paused", attempts);
            set_last_boot("paused: earlier starts never became healthy");
            boot_trigger_remove();
            idx_free(&x);
            close(lock);
            return 0;
        } else {
            boot_attempts = attempts;
            /* one with modules is counted by itself: the base alone has its tries still to come */
            if (!modules_choose(1) && count_write(p, attempts + 1) < 0) {
                tgc_log('E', "tgd", "boot: cannot count the attempt, stock UI");
                idx_free(&x);
                close(lock);
                return 0;
            }
            cut_here("start-counted");
            g_rescue_next = rescue_ready(&x);
        }
    }

    if (!boot) {
        modules_look(&x);
        if (!rescue) modules_choose(0);
    }

    /* Plant before touching the UI: a crash during the start then still retries
     * on the next boot, and a manual start repairs a wiped /cache. A failed
     * plant costs the next boot (stock UI), never this one. */
    if (armed && !rescue_try && !boot_trigger_present() && boot_trigger_plant() < 0)
        tgc_log('W', "tgd", "%s: boot trigger not planted; the next boot is the stock UI", mode);

    if (rescue) cut_here("rescue-planted");

    char real[PATH_MAX];
    int expected = 0;
    tgd_cores cores;
    int pin;
    char *preload = load_version(&x, rescue, &expected, &cores, real, &pin);
    close(admission);
    if (!preload) {
        idx_free(&x);
        tgc_log('E', "tgd", "%s: cannot resolve %s", mode, TG_PATH_CURRENT);
        return boot ? 0 : tgd_fail("cannot resolve current version");
    }
#ifndef TG_FLAT
    /* every boot gate has passed: permissive from here, or no session */
    if (boot && selinux_permissive("tgd", "boot") < 0) {
        /* counts as a failed start: a switch that cannot succeed fails on every boot, and the
         * ladder pauses boot start after that like after any other failed start */
        tgc_log('W', "tgd", "boot: SELinux switch failed, stock UI");
        set_last_boot("skipped: SELinux switch failed");
        idx_free(&x);
        free(preload);
        close(lock);
        return 0;
    }
    /* only now: with the protection on they might not be readable, and all of them would look damaged */
    if (modules_load(&x) < 0) {
        idx_free(&x);
        free(preload);
        if (boot) {
            boot_failed("failed: the modules cannot be read");
            if (!g_term) usb_mode_start();
        }
        close(lock);
        return boot ? 0 : tgd_fail("the modules cannot be read (see the log)");
    }
    if (modules_run()) {
        const int held_until_then = pin;        /* the version is pinned all the time */
        free(preload);
        preload = load_version(&x, rescue, &expected, &cores, real, &pin);
        close(held_until_then);
        if (!preload) {
            idx_free(&x);
            tgc_log('E', "tgd", "%s: cannot resolve %s", mode, TG_PATH_CURRENT);
            if (boot) boot_failed("failed: the version cannot be read");
            close(lock);
            return boot ? 0 : tgd_fail("cannot resolve current version");
        }
    }
    /* before anything of ours runs, and before a report or a request is read there */
    int in_ram = run_in_ram(&lock, boot) == 0;
    tr = in_ram || tr == TREE_OWED || modules_run() ? tgd_tree_ensure(&x, err, sizeof err) : 0;
    int refuses = in_ram ? 0 : run_refuses(rescue);
    if (refuses) snprintf(err, sizeof err, "nothing can be written into run: %s", strerror(refuses));
    if (tr < 0 || tr == TREE_OWED || refuses) {
        tgc_log('E', "tgd", "%s: %s, stock UI", mode, err);
        idx_free(&x);
        free(preload);
        if (boot) {                     /* nothing ran: not an attempt */
            /* a folder may be missing for a module only: its try stays counted, and in the end rescue comes */
            if (!refuses) modules_keep_count();
            if ((rescue ? rescue_clear() : give_back(boot_attempts)) < 0) tgc_log('E', "tgd", "boot: cannot give the attempt back; this boot counts as one");
            set_last_boot(!refuses ? "skipped: a folder is missing and cannot be made"
                          : tgc_is_full(refuses) ? "skipped: the storage is full" : "skipped: nothing can be written into run");
            if (!rescue && !g_term) usb_mode_start();   /* the USB mode does not depend on the mods */
        }
        close(lock);
        return boot ? 0 : tgd_fail("%s", err);
    }
    if (tr > 0) tgc_log('W', "tgd", "%s: %s", mode, err);
    if (modules_report() < 0) {         /* a failed start: the next one runs other modules, or none */
        idx_free(&x);
        free(preload);
        if (boot) {
            boot_failed("failed: the modules' folders cannot be written down");
            if (!g_term) usb_mode_start();
        }
        close(lock);
        return boot ? 0 : tgd_fail("the modules' folders cannot be written down (see the log)");
    }
#endif
    idx_free(&x);

    /* The child inherits session.lock. Once the caller sees "started", an immediate Stop must find the lock held, and its
     * request must survive: so after the stale one is cleared. And after run/ has moved into RAM: the parent has the lock
     * open there, and what another process has in use can keep run/ on flash (runram.c in_use). */
    if (detach && daemonize() < 0) return tgd_fail("cannot detach: %s", strerror(errno));

    /* it reads the earlier version whole, which the policy may forbid while enforcing; DJI's UI still runs */
    rescue_info info = {0};
    if (rescue) {
        rescue_describe(&info, rescue_why);
        info.rehearse = rescue_try;
    }

    if (!detach && !boot) {
        /* foreground start from a shell: report before blocking */
        printf("started\n");
        fflush(stdout);
    }

    clear_run();
    tgc_log('I', "tgd", "%s: starting dji_glasses with %d module(s)", mode, expected);
    /* a shorter wait only when the last start was healthy; the count of failed starts stays as it is */
    char note[TGC_PATH_MAX];
    statef(note, sizeof note, FAST_NOTE);
    const long usual = UI_SETTLE_MS, settle = boot && !rescue && boot_attempts == 0 && !modules_failed() ? fast_settle(note, usual) : usual;
    int short_wait = settle < usual;
    if (short_wait) tgc_log('I', "tgd", "boot: DJI's screen may be stopped after %ld s", settle / 1000);
    int kept = stop_stock(settle, rescue ? 0 : keys_until, held, boot && !rescue);
    if (kept == 3 && back_late(&preload, &expected, real, &pin)) {
        /* as after Back in the first second: the start with the mods is not counted */
        if (give_back(boot_attempts) < 0) tgc_log('E', "tgd", "boot: cannot give the attempt back; this boot counts as one");
        cut_here("rescue-late");
        rescue = 1;
        rescue_describe(&info, RESCUE_WHY_BACK);
        if (short_wait) fast_settle_fine(note);
        short_wait = 0;
        kept = stop_stock(usual, 0, 0, 0);
    }
    plat_key_watch_end();
    if (kept && short_wait) fast_settle_fine(note);
    if (kept) {
        /* stopped before anything was taken over: the stock UI simply stays */
        runf(p, sizeof p, TG_FILE_STOP_REQ);
        unlink(p);
        if (kept == 3) tgc_log('I', "tgd", "boot: Back used before the stop, stock UI");
        else if (kept > 0) tgc_log('I', "tgd", "%s: stop requested before the stock UI was stopped; it stays", mode);
        else tgc_log('W', "tgd", "%s: no stock UI to take over from", mode);
        if (boot) {
            if ((rescue ? rescue_clear() : give_back(boot_attempts)) < 0)    /* nothing ran: not an attempt */
                tgc_log('E', "tgd", "boot: cannot give the attempt back; this boot counts as one");
            set_last_boot(kept == 3 ? "bypassed: BACK at power-on" : kept > 0 ? "stopped before the start" : "skipped: the stock UI did not start");
        }
        if (boot && !rescue && !g_term) usb_mode_start();   /* the USB mode does not depend on the mods */
        free(preload);
        close(lock);
        return 0;
    }

    if (rescue) {
        g_ui_taken = 1;
        int rc = rescue_run(preload, expected, real, &info);
        close(pin);
        free(preload);
        runf(p, sizeof p, TG_FILE_SESSION);
        unlink(p);
        close(lock);
        return rc;
    }

    int64_t window_start = tgc_mono_ms(), started;
    int64_t healthy_at = 0;
    int crashes = 0, healthy = 0, rc = 0, told = 0;
    int early = 0;                /* ends of the UI before the modules have lasted, -1: they have. Without a time limit, unlike `crashes` */
    after_t after = {0};          /* apps for the UI a reload brings up, once it runs */
    /* boot: the attempt stays open until the first healthy UI or a host's stop or update. A
     * failure after that falls back to stock but does not count: a panic, a hang or a power cut
     * then no longer pauses boot start, but each boot runs long enough to turn tinkerglass off. */
    int attempt = boot;
    g_ui_taken = 1;
    pid_t child = spawn_ui(preload, expected);
    started = tgc_mono_ms();
    write_session(mode, child, 0, real, 0);
    cores_poll(&cores);    /* hub and link after the UI: they never delay the UI's start */
    if (boot) usb_mode_start();   /* after every boot gate (BACK bypass included); detached */
    else usb_card_start();

    for (;;) {
        tgc_sleep_ms(200);
        cores_poll(&cores);
        reap_left();
        int power = take_power_request();
        runf(p, sizeof p, TG_FILE_STOP_REQ);
        if (power || stop_requested()) {
            unlink(p);
            if (!g_term && !power) tgc_log('I', "tgd", "%s: stop requested", mode);
            cores_term_starters(&cores);  /* no app or service starts from here on */
            stop_apps();       /* before the hub (they are its clients) and the UI */
            cores_term(&cores);    /* the hub stops its hardware while the UI is handed back */
            if (!g_term && !power) let_ui_settle(proc_age_ms(child), "the modded UI");
            /* A host's request before the health check is not a failed start (someone is in
             * control); init's SIGTERM then still counts as one. */
            if (attempt && !g_term) boot_ok("ok (stopped from a host)");
            /* Init kills a host-started session without SIGTERM (measured), so our part stops
             * above; the UI stays and takes the shutdown like the stock one. */
            if (power && (power == POWER_OFF ? tgd_power_off() : tgd_power_reboot()) == 0) break;
            kill_child(child, "the modded UI");
            restore_stock("session stopped");
            break;
        }
        /* switch (a host installed a new version while this session ran): the new version's
         * UI, hub and apps, without the stock UI in between, so no stock UI has to settle
         * first. When tgd itself changed, this process becomes the new version's tgd (exec, same
         * pid, init's service or the detached start alike) and that one starts the session. */
        runf(p, sizeof p, TG_FILE_SWITCH_REQ);
        int selecting = -1;
        if (tgc_exists(p)) {
            selecting = tgd_lock_vendor(LOCK_SH | LOCK_NB);
            if (selecting < 0 && errno != EWOULDBLOCK) { unlink(p); tgc_log('E', "tgd", "cannot lock /vendor for switch"); }
        }
        if (selecting >= 0) {
            unlink(p);
            idx_t nx;
            char nreal[PATH_MAX];
            int nexp = 0, npin;
            tgd_cores ncores;
            char *npre = NULL;
            int fresh = modules_run();      /* the next tgd reads the modules anew, also when it is the same program */
            if (tgd_load_current(&nx, err, sizeof err) == 0) {
                char terr[300] = "";
                if (tgd_tree_ensure(&nx, terr, sizeof terr) != 0) tgc_log('W', "tgd", "%s: %s", mode, terr);
                fresh |= modules_taken(&nx);
                npre = load_version(&nx, 0, &nexp, &ncores, nreal, &npin);
                idx_free(&nx);
            }
            close(selecting);
            if (!npre) {
                tgc_log('E', "tgd", "%s: switch: cannot load the installed version (%s); this one keeps running", mode, err);
                continue;
            }
            tgc_log('I', "tgd", "%s: switching to %s (%d module(s))", mode, strrchr(nreal, '/') + 1, nexp);
            let_ui_settle(proc_age_ms(child), "the modded UI");
            cores_term_starters(&cores);
            stop_apps();
            cores_term(&cores);
            kill_child(child, "the modded UI");
            cores_finish(&cores);
            /* What the old version's writers left for its next UI names its entries: dropped
             * once they all stopped, a console's last publish included. */
            if (after.n) tgc_log('W', "tgd", "%s: switch: %d app(s) for after the reload not started", mode, after.n);
            after.n = 0;
            runf(p, sizeof p, TG_FILE_LAUNCH_AFTER);
            tg_request_drop(p);
            runf(p, sizeof p, TG_FILE_RELOAD_REQ);
            unlink(p);
            /* the boot itself went fine; what follows is a host's update */
            if (attempt) boot_ok("ok (updated from a host)");
            attempt = 0;
            if (fresh || tgd_changes(nreal)) {
                char next[PATH_MAX];
                snprintf(next, sizeof next, "%s/%s", nreal, TG_FILE_TGD);
                tgc_log('I', "tgd", "%s: %s: handing the session over to %s's", mode, tgd_changes(nreal) ? "tgd changed" : "modules", strrchr(nreal, '/') + 1);
                /* the session lock and the version pins are close-on-exec: the new tgd takes them anew */
                hold_hangup(1);
                execl(next, "tgd", "start", "--handover", (char *)NULL);
                tgc_log('E', "tgd", "%s: cannot run the new tgd (%s); leaving this session stopped", mode, strerror(errno));
                free(npre);
                close(npin);
                restore_stock("cannot run the new tgd");
                rc = 1;
                break;
            }
            mode = "start";
            free(preload);
            close(pin);
            pin = npin;
            preload = npre;
            strcpy(real, nreal);
            expected = nexp;
            cores = ncores;
            clear_child_files();
            crashes = 0;
            window_start = tgc_mono_ms();
            child = spawn_ui(preload, expected);
            started = tgc_mono_ms();
            healthy = 0;
            write_session(mode, child, 0, real, 0);
            cores_poll(&cores);
            continue;
        }
        /* reload (the settings app changed a mod's config): a fresh UI, not a crash */
        runf(p, sizeof p, TG_FILE_RELOAD_REQ);
        if (tgc_exists(p)) {
            unlink(p);
            tgc_log('I', "tgd", "%s: reloading the UI (settings changed)", mode);
            let_ui_settle(proc_age_ms(child), "the modded UI");
            stop_apps();
            kill_child(child, "the modded UI");
            take_after(&after, mode);   /* the console hands its apps on before it asks for the reload */
            clear_child_files();
            child = spawn_ui(preload, expected);
            started = tgc_mono_ms();
            healthy = 0;
            write_session(mode, child, 0, real, 0);
            continue;
        }
        if (after.n && ui_running(child, expected)) hand_after(&after, mode);
        int status;
        pid_t r = waitpid(child, &status, WNOHANG);
        if (r == child) {
            char why[64];
            describe(status, why, sizeof why);
            stop_apps();   /* the next UI (modded or stock) needs the display back */
            runf(p, sizeof p, TG_FILE_RESTART_REQ);
            if (tgc_exists(p)) {
                unlink(p);
                tgc_log('I', "tgd", "dji_glasses %s on request, restarting", why);
            } else {
                record_crash(why);
                if (early >= 0 && ++early == TG_LIMIT_CRASH_MAX && told) modules_did_not_last();
                if (tgc_mono_ms() - window_start > CRASH_WINDOW_MS) {
                    window_start = tgc_mono_ms();
                    crashes = 0;
                }
                if (++crashes >= TG_LIMIT_CRASH_MAX) {
                    cores_term(&cores);
                    fall_back("crash loop", attempt ? "failed: crash loop" : NULL, &cores);
                    rc = 1;
                    break;
                }
                tgc_sleep_ms((int)RESPAWN_MS);
            }
            clear_child_files();
            child = spawn_ui(preload, expected);
            started = tgc_mono_ms();
            healthy = 0;
            write_session(mode, child, 0, real, 0);
            continue;
        }
        if (short_wait && healthy && tgc_mono_ms() - window_start >= LASTED_MS) {
            fast_settle_fine(note);
            short_wait = 0;
        }
        if (healthy && early >= 0 && tgc_mono_ms() - healthy_at >= SET_LASTED_MS) {
            modules_lasted();
            early = -1;
        }
        if (!healthy && tgc_mono_ms() - started >= HEALTH_CHECK_MS) {
            char report[300];
            if (is_healthy(child, expected, report, sizeof report)) {
                healthy = 1;
                /* a crash recorded before is history now (the log keeps it): hosts show
                 * last_crash for as long as it exists */
                statef(p, sizeof p, TG_FILE_LAST_CRASH);
                unlink(p);
                healthy_at = tgc_mono_ms();
                /* first: who reads "healthy" can count on it, also when the power goes then */
                if (early >= 0) modules_healthy();
                if (early >= 0 && SET_LASTED_MS <= 0) { modules_lasted(); early = -1; }
                write_session(mode, child, 1, real, 0);
                if (!told) {
                    const char *why;
                    int instead;
                    const char *part = modules_missed(&why, &instead);
                    if (part) module_word(real, part, why, instead);
                    told = 1;
                }
                tgc_log('I', "tgd", "%s: healthy (%s)", mode, report);
                static int cleared;
                if (!rescue && !cleared++) tgc_cfg_clear_left();        /* only now: no start waits for it */
                if (attempt) boot_ok("ok");
                attempt = 0;
            } else {
                char why[400];
                snprintf(why, sizeof why, "not healthy after %ld s (%s)", HEALTH_CHECK_MS / 1000, report);
                record_crash(why);
                cores_term_starters(&cores);
                stop_apps();
                cores_term(&cores);
                kill_child(child, "the modded UI");
                fall_back("not healthy", attempt ? "failed: not healthy" : NULL, &cores);
                rc = 1;
                break;
            }
        }
    }
    if (short_wait && healthy && !rc) fast_settle_fine(note);     /* ended in order */
    if (cores_finish(&cores)) stop_services();   /* after the stock UI is back; bounded */
    close(pin);
    free(preload);
    runf(p, sizeof p, TG_FILE_SESSION);
    unlink(p);
    close(lock);
    return rc;
}

/* handover: the previous tgd stopped its UI and exec'd this one (the stock UI is not running).
 * Whatever keeps this session from starting (the kill switch, a stop asked for during the switch,
 * a failure) must bring the stock UI back, as the old tgd's stop would have; not when a start that
 * came between took the session lock (its session owns the screen). */
int cmd_session(int boot, int detach, int handover, int rescue_try) {
    int rc = session(boot, detach, handover, rescue_try);
    if (handover && !g_ui_taken && !g_lock_held) restore_stock("the handed-over session did not start");
    radioback_wait();
    return rc;
}
