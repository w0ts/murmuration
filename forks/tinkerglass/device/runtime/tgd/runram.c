/*
 * run/ in RAM. A start is judged by a report in run/, and requests, locks and the receivers' word are
 * files there too: with a full /data none of them can be written, and good starts count as failed.
 * So a session puts a tmpfs over run/ before anything of ours runs. Whatever goes wrong on the way:
 * run/ stays the folder on flash, as before this existed.
 *
 * Never twice, and never over something in use. What this power-on has written so far moves along: the
 * home screen's part in the UI keeps there how many aircraft were lost since power-on.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

#include "session.h"

#define RAM_BYTES (24L << 20)       /* a limit, not taken: a screenshot is 8.3 MB, Raven's picture buffer 3.5 MB */
#define RAM_FILES 2048
#define COPY_MAX (256 << 10)        /* what is larger is a picture */
#define COPY_DEPTH 8
#define MOUNT_TRIES 10              /* the policy can still refuse for a moment after the switch to permissive */
#define FIRST_MARK TG_PATH_RAM_TMP "/tinkerglass-started"

/* Read after a crash and a power-off, or large: these stay on flash. */
static const struct { const char *dir, *file; } LOGS[] = {
    { "analog", "service.log" }, { "fpvos", "fpvos.log" }, { "open_ofdm", "open_ofdm.log" }, { "twotoz_analog", "analog_view.log" },
};

static int ends_with(const char *s, const char *end) {
    size_t l = strlen(s), e = strlen(end);
    return l >= e && !strcmp(s + l - e, end);
}

/* The path of something open or bound below `dir`, in any process but this one. 1: found, or not to be told. */
static int in_use(const char *dir, char *what, size_t n) {
    char p[64], fdp[352], to[PATH_MAX], line[PATH_MAX + 128];
    size_t l = strlen(dir);
    FILE *u = fopen("/proc/net/unix", "re");
    while (u && fgets(line, sizeof line, u)) {
        const char *at = strstr(line, dir);
        if (!at || at[l] != '/') continue;
        snprintf(what, n, "%.*s", (int)strcspn(at, "\n"), at);
        fclose(u);
        return 1;
    }
    if (u) fclose(u);
    DIR *all = opendir("/proc");
#ifdef TG_HOST
    if (!all) return 0;             /* a Mac */
#endif
    if (!all) { snprintf(what, n, "/proc: %s", strerror(errno)); return 1; }
    int found = 0;
    struct dirent *e, *f;
    while (!found && (e = readdir(all))) {
        long pid = strtol(e->d_name, NULL, 10);
        if (pid <= 0 || pid == getpid()) continue;
        snprintf(p, sizeof p, "/proc/%ld/fd", pid);
        DIR *fds = opendir(p);
        if (!fds) continue;         /* it has ended */
        while (!found && (f = readdir(fds))) {
            snprintf(fdp, sizeof fdp, "%s/%s", p, f->d_name);
            ssize_t r = readlink(fdp, to, sizeof to - 1);
            if (r <= 0) continue;
            to[r] = 0;
            if (strncmp(to, dir, l) || to[l] != '/') continue;
            snprintf(what, n, "%s (pid %ld)", to, pid);
            found = 1;
        }
        closedir(fds);
    }
    closedir(all);
    return found;
}

static int copy_file(const char *from, const char *to, const struct stat *st) {
    char *b = malloc((size_t)st->st_size + 1);
    int in = b ? open(from, O_RDONLY | O_NOFOLLOW | O_CLOEXEC) : -1;
    int out = in < 0 ? -1 : open(to, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    int ok = out >= 0;
    for (off_t at = 0; ok && at < st->st_size;) {
        ssize_t r = read(in, b, (size_t)(st->st_size - at));
        if (r < 0 && errno == EINTR) continue;
        ok = r > 0 && write(out, b, (size_t)r) == r;
        at += r;
    }
    const struct timespec times[2] = { st->st_mtim, st->st_mtim };
    ok = ok && fchmod(out, st->st_mode & 07777) == 0 && futimens(out, times) == 0;
    if (out >= 0) close(out);
    if (in >= 0) close(in);
    free(b);
    return ok ? 0 : -1;
}

/* The regular files below `from`. Not what is mounted there (the new folder itself), not the logs, not our lock (held, not copied), no links and no sockets. */
static int carry(const char *from, const char *to, int depth) {
    struct stat top;
    DIR *d = opendir(from);
    if (!d) return -1;
    if (fstat(dirfd(d), &top) < 0) { closedir(d); return -1; }
    struct dirent *e;
    int rc = 0;
    while (!rc && (e = readdir(d))) {
        char a[TGC_PATH_MAX], b[TGC_PATH_MAX];
        struct stat st;
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        if (snprintf(a, sizeof a, "%s/%s", from, e->d_name) >= (int)sizeof a ||
            snprintf(b, sizeof b, "%s/%s", to, e->d_name) >= (int)sizeof b) { errno = ENAMETOOLONG; rc = -1; break; }
        if (lstat(a, &st) < 0) { rc = errno == ENOENT ? 0 : -1; continue; }
        if (S_ISDIR(st.st_mode) && st.st_dev != top.st_dev) continue;
        if (S_ISDIR(st.st_mode)) {
            if (depth == 0) { errno = ELOOP; rc = -1; }
            else if ((mkdir(b, 0700) < 0 && errno != EEXIST) || chmod(b, st.st_mode & 07777) < 0) rc = -1;
            else rc = carry(a, b, depth - 1);
        } else if (S_ISREG(st.st_mode) && st.st_size <= COPY_MAX && !ends_with(e->d_name, ".log") &&
                   strcmp(e->d_name, "session.lock")) {
            rc = copy_file(a, b, &st);
        }
    }
    int err = errno;
    closedir(d);
    errno = err;
    return rc;
}

/* All of run/. Its folder ui may lie below the new one by now (plat_ram_make): `ui` was opened before that. */
static int carry_all(const char *run, int ui, const char *stage) {
    char from[64], to[TGC_PATH_MAX + 8];
    struct stat st;
    snprintf(from, sizeof from, "/proc/self/fd/%d", ui);
    snprintf(to, sizeof to, "%s/ui", stage);
    if (carry(run, stage, COPY_DEPTH) < 0 || fstat(ui, &st) < 0) return -1;
    if (tgc_exists(to)) return 0;           /* it did not */
    return mkdir(to, 0700) < 0 || chmod(to, st.st_mode & 07777) < 0 ? -1 : carry(from, to, COPY_DEPTH - 1);
}

static void link_logs(const char *run) {
    for (size_t i = 0; i < sizeof LOGS / sizeof LOGS[0]; i++) {
        char dir[TGC_PATH_MAX], at[TGC_PATH_MAX], to[TGC_PATH_MAX], name[80];
        snprintf(name, sizeof name, "%s.%s", LOGS[i].dir, LOGS[i].file);
        tgc_join(to, sizeof to, TG_PATH_LOG, name);
        if (snprintf(dir, sizeof dir, "%s/%s", run, LOGS[i].dir) >= (int)sizeof dir ||
            snprintf(at, sizeof at, "%s/%s", dir, LOGS[i].file) >= (int)sizeof at ||
            (mkdir(dir, TG_TREE_DATA_MODE) < 0 && errno != EEXIST) || chmod(dir, TG_TREE_DATA_MODE) < 0 || symlink(to, at) < 0)
            tgc_log('W', "tgd", "run in RAM: %s is lost at power-off: %s", name, strerror(errno));
    }
}

/* 1: no session before this one since power-on. Not to be told: 0, so that what is there moves along. */
static int first_start(int boot) {
    char p[TGC_PATH_MAX];
    tgc_path(p, sizeof p, FIRST_MARK);
    int fd = open(p, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (fd < 0) return 0;
    close(fd);
    return boot;
}

/* What came for this session between the copy and the mount. */
static void take_late(int under, const char *name) {
    char p[TGC_PATH_MAX];
    if (faccessat(under, name, F_OK, 0) < 0) return;
    runf(p, sizeof p, name);
    if (!tgc_exists(p)) tgc_write_str(p, "1\n");
    unlinkat(under, name, 0);        /* else it would be found there again at every power-on */
}

int run_in_ram(int *lock, int boot) {
    char run[TGC_PATH_MAX], ui[TGC_PATH_MAX], stage[TGC_PATH_MAX], p[TGC_PATH_MAX + 16], what[300] = "";
    int first = first_start(boot), new_lock = -1;
    tgc_path(run, sizeof run, TG_PATH_RUN);
    if (plat_is_ram_over(run)) return 0;
    if (in_use(run, what, sizeof what)) {
        tgc_log('W', "tgd", "run stays on flash: in use: %s", what);
        return -1;
    }
    int under = open(run, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (under < 0) return -1;
    int ui_under = openat(under, "ui", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (first) unlinkat(under, TG_FILE_SWITCH_REQ, 0);      /* from before the power-off: that version starts now anyway */
    /* made ready on a folder that is always there: a full /data takes no new one */
    tgc_path(ui, sizeof ui, TG_PATH_RUN_UI);
    int up = -1;
    for (int i = 0; i < MOUNT_TRIES && up < 0; i++) {
        if (i) tgc_sleep_ms(100);
        up = plat_ram_make(ui, RAM_BYTES, RAM_FILES, stage, sizeof stage);
    }
    if (up < 0) { snprintf(what, sizeof what, "mount: %s", strerror(errno)); goto flash; }
    if (chmod(stage, TG_TREE_DATA_MODE) < 0 || plat_set_label(stage, TG_TREE_DATA_LABEL) < 0) { snprintf(what, sizeof what, "its label or mode"); goto drop; }
    if (!first && (fail_here("ram-carry") || carry_all(run, ui_under, stage) < 0)) {
        snprintf(what, sizeof what, "copying what is there: %s", strerror(errno));
        goto drop;
    }
    link_logs(stage);
    snprintf(p, sizeof p, "%s/session.lock", stage);
    new_lock = open(p, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (new_lock < 0 || flock(new_lock, LOCK_EX | LOCK_NB) < 0) { snprintf(what, sizeof what, "its lock: %s", strerror(errno)); goto drop; }
    if (plat_ram_put(stage, run) < 0) { snprintf(what, sizeof what, "cannot put it over run: %s", strerror(errno)); goto drop; }
    take_late(under, TG_FILE_STOP_REQ);
    take_late(under, TG_FILE_SWITCH_REQ);
    close(under);
    close(ui_under);
    /* The lock below stays held by this process: one that had opened it before the mount must not get it. */
    *lock = new_lock;
    tgc_log('I', "tgd", "run is in RAM%s", first ? "" : ", with what was there");
    return 0;
drop:
    if (new_lock >= 0) close(new_lock);
    plat_ram_drop(stage);
flash:
    close(under);
    if (ui_under >= 0) close(ui_under);
    tgc_log('W', "tgd", "run stays on flash: %s", what);
    return -1;
}
