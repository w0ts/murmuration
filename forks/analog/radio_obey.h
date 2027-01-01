/*
 * radio_obey.h — a receiver mod's side of radio_want.h. The same file is in each of our forks; the original is the home
 * mod's (mods/home/radio), test/run.sh compares them.
 *
 * In a product that Home runs the mod starts and stops only as the file says, also while Home itself is missing or left
 * out: then it does nothing. In any other (radio_managed() is 0) the mod works as its authors made it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_OBEY_H
#define RADIO_OBEY_H

#include <signal.h>
#include <stdint.h>
#include <sys/stat.h>
#include <sys/types.h>
#ifdef __linux__
#include <sys/sysmacros.h>
#endif

#include "radio_want.h"

#ifndef RADIO_ROOT                  /* tests have their own */
#define RADIO_ROOT      "/data/tinkerglass"
#define RADIO_HOME_DIR  "/vendor/tinkerglass/current/mods/home"
#endif
#ifndef RADIO_HOME_MARK             /* a file of the base: Home runs this product. Home may be a module on /data, and that one can be missing */
#define RADIO_HOME_MARK "/vendor/tinkerglass/current/by_home"
#endif
#define RADIO_AGAIN_MS  5000        /* a receiver that was told to stop and still runs is told again */

enum { RADIO_DO_NOTHING = 0, RADIO_DO_START, RADIO_DO_STOP,
       RADIO_DO_CHANGE /* it runs, and is asked for something else: another channel, or one after the scan */ };

typedef struct {
    unsigned served;                /* the request that was started or found running */
    int64_t stopped;                /* when it was last told to stop; 0: not since it ran */
} radio_obey;

/* Does Home run this product? By the base's mark, or as part of the version that runs */
static inline int radio_managed(void) { return access(RADIO_HOME_MARK, F_OK) == 0 || access(RADIO_HOME_DIR, F_OK) == 0; }

/* The request that stands now: the last whole one of this power-on that this thread has read. One read may fail (no file handle, say),
 * and a receiver in flight is not to end for that. "": there was none yet */
static inline const char *radio_wanted_text(void) {
    static __thread char last[512];
    char text[sizeof last], boot[64];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (radio_read(RADIO_ROOT "/" RADIO_WANT_FILE, text, sizeof text) > 0 && radio_want_parse(text, boot).seq) memcpy(last, text, strlen(text) + 1);
    return last;
}
/* seq 0: nobody can tell. Then its source is "none", but nothing is stopped for that */
static inline radio_want radio_wanted_now(void) {
    char boot[64] = "";
    const char *text = radio_wanted_text();
    (void)radio_field(text, "boot", boot, sizeof boot);
    return radio_want_parse(text, boot);
}

static inline int radio_is_wanted(const char *me) {
    const radio_want w = radio_wanted_now();
    return !strcmp(w.source, me);
}
/* Somebody else is wanted, or none, and that is certain */
static inline int radio_is_unwanted(const char *me) {
    const radio_want w = radio_wanted_now();
    return w.seq && strcmp(w.source, me) != 0;
}

/* What to do now. Each request is started once: a receiver that ends by itself stays ended. now: any clock in ms, > 0. */
static inline int radio_obey_step(radio_obey *o, const radio_want *w, const char *me, int running, int64_t now) {
    if (!w->seq) return RADIO_DO_NOTHING;
    if (strcmp(w->source, me) != 0) {
        if (!running) { o->stopped = 0; return RADIO_DO_NOTHING; }
        if (o->stopped && now - o->stopped < RADIO_AGAIN_MS) return RADIO_DO_NOTHING;
        o->stopped = now;
        return RADIO_DO_STOP;
    }
    o->stopped = 0;
    if (w->seq == o->served) return RADIO_DO_NOTHING;
    /* "up" already: a receiver that keeps its lock from the scan to a channel is up as soon as it is asked. Only when
     * nothing was served yet (DJI's UI started again) it means a picture that goes on. */
    const int goes_on = w->up && (!running || !o->served);
    o->served = w->seq;
    if (goes_on) return RADIO_DO_NOTHING;
    return running ? RADIO_DO_CHANGE : RADIO_DO_START;
}

/* ---- "our firmware is on the radio": <the mod's run directory>/radio, this boot's id ----
 * Taken before the radio is touched, dropped only when DJI's firmware is known to be back. What a killed receiver leaves
 * behind is then seen, and nothing else is started on top of it. Only kept with the home screen. */
static inline int radio_text_store(const char *path, const char *text);
static inline int radio_note_take(const char *path) {
    char boot[64], text[72], old[72];
    if (!radio_managed()) return 0;
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (!boot[0]) return -1;
    snprintf(text, sizeof text, "%s\n", boot);
    if (radio_text_store(path, text) == 0) return 0;
    /* No room. An earlier note of this boot is whole still, and says the same */
    if (radio_read(path, old, sizeof old) <= 0) return -1;
    old[strcspn(old, "\n")] = 0;
    return strcmp(old, boot) ? -1 : 0;
}
static inline void radio_note_drop(const char *path) { (void)unlink(path); }

/* ---- asked to end without a file: where the storage is full ----
 * Who holds the lock at `path`; 0: nobody, or not known */
static inline int radio_lock_holder(const char *path) {
    struct stat st;
    char line[256];
    int pid = 0;
    FILE *f = stat(path, &st) == 0 ? fopen("/proc/locks", "re") : NULL;
    if (!f) return 0;
    while (!pid && fgets(line, sizeof line, f)) {       /* "1: FLOCK  ADVISORY  WRITE 1234 fe:01:5678 0 EOF" */
        unsigned a, b;
        unsigned long inode;
        int of;
        if (sscanf(line, "%*d: FLOCK %*s WRITE %d %x:%x:%lu", &of, &a, &b, &inode) == 4 && of > 1 &&
            a == (unsigned)major(st.st_dev) && b == (unsigned)minor(st.st_dev) && inode == (unsigned long)st.st_ino) pid = of;
    }
    fclose(f);
    return pid;
}
/* It gets SIGTERM if its command line has `name` in it. 0, or -1: nobody was asked */
static inline int radio_end_holder(const char *path, const char *name) {
    char cmd[300], proc[48];
    const int pid = radio_lock_holder(path);
    snprintf(proc, sizeof proc, "/proc/%d/cmdline", pid);
    return pid && radio_read(proc, cmd, sizeof cmd) > 0 && strstr(cmd, name) ? kill(pid, SIGTERM) : -1;
}

/* ---- its service is gone, and our firmware is still on the radio ----
 * Only the home screen starts a receiver again. After a crash it asks for the same once more, and the radio is kept for that:
 * DJI's firmware is not loaded in between, only to be thrown out again. At once it goes back when something else is wanted, the
 * receiver has said why it gave up, or it only looked for the paired aircraft; and when the home screen asks nothing for
 * RADIO_KEEP_MS (it is gone too). That is longer than the home screen waits for a start.
 * Never while an aircraft on DJI's link is armed: that link is only there when DJI's firmware runs already (an earlier try came
 * through late, and the note is still there), and to put it back is to reset it in flight. */
#define RADIO_KEEP_MS   45000
typedef struct { unsigned seq; int64_t since; } radio_gap;

/* This request has a reason why it ended or did not start. Not one that only says why the channel stays (radio_refuse_say) */
static inline int radio_why_said(const radio_want *w) {
    char text[200], seq[16], stays[4];
    return radio_read(RADIO_ROOT "/" RADIO_WHY_FILE, text, sizeof text) > 0 && radio_field(text, "seq", seq, sizeof seq) &&
           strtoul(seq, NULL, 10) == w->seq && !radio_field(text, "stays", stays, sizeof stays);
}
/* note: ours, of this boot, is there. 1: put DJI's firmware back now. now: any clock in ms, > 0 */
static inline int radio_give_back(radio_gap *g, const radio_want *w, const char *me, int running, int note, int flying, int64_t now) {
    const radio_gap none = { 0 };
    if (running || !note) { *g = none; return 0; }
    if (flying) return 0;
    if (!radio_managed() || (w->seq && strcmp(w->source, me) != 0) || !strcmp(w->channel, RADIO_PROBE) || radio_why_said(w)) return 1;
    if (!g->since || g->seq != w->seq) *g = (radio_gap){ .seq = w->seq, .since = now };
    return now - g->since >= RADIO_KEEP_MS;
}

/* ---- how it ended ---- */
/* The user ended me, not a fault: see RADIO_LEFT_FILE. Before the lock is let go. */
static inline int radio_left_say(const char *me) {
    return radio_managed() ? radio_text_store(RADIO_ROOT "/" RADIO_LEFT_FILE, me) : 0;
}
/* I cannot start, or not go on: one line in plain words, for the home screen, as soon as it is known. The first reason
 * stands. Nothing is written when the home screen has asked for something else meanwhile. */
static inline int radio_why_store(const char *me, const char *why, const char *stays) {
    char text[160], old[160], seq[16];
    if (!radio_managed()) return 0;
    const radio_want w = radio_wanted_now();
    if (strcmp(w.source, me) != 0) return 0;
    if (radio_read(RADIO_ROOT "/" RADIO_WHY_FILE, old, sizeof old) > 0 && radio_field(old, "seq", seq, sizeof seq) &&
        strtoul(seq, NULL, 10) == w.seq) return 0;
    snprintf(text, sizeof text, "seq=%u\nsource=%s\n%swhy=%.*s\n", w.seq, me, stays, RADIO_WHY_MAX - 1, why);
    return radio_text_store(RADIO_ROOT "/" RADIO_WHY_FILE, text);
}
static inline int radio_why_say(const char *me, const char *why) { return radio_why_store(me, why, ""); }
/* Another channel was asked for, and I cannot change to it: my picture goes on as it was. Home then asks for the old one again, "up" */
static inline int radio_refuse_say(const char *me, const char *why) { return radio_why_store(me, why, "stays=1\n"); }
/* ---- the scan's results (home/ui/levels.h): "<MHz> <dBm> <video>" a line, whole each time ---- */
#define RADIO_LEVELS RADIO_ROOT "/run/radio/levels"
static inline int radio_scan_wanted(const char *me) {
    const radio_want w = radio_wanted_now();
    return radio_managed() && !strcmp(w.source, me) && !strcmp(w.channel, RADIO_SCAN);
}
/* A small file, whole or not at all */
static inline int radio_text_store(const char *path, const char *text) {
    char tmp[300];
    const size_t n = strlen(text);
    if (snprintf(tmp, sizeof tmp, "%s.tmp", path) >= (int)sizeof tmp) return -1;
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    const int whole = write(fd, text, n) == (ssize_t)n;
    if (close(fd) == 0 && whole && rename(tmp, path) == 0) return 0;
    (void)unlink(tmp);
    return -1;
}
static inline int radio_levels_store(const char *path, const char *text) { return radio_text_store(path, text); }
static inline int radio_note_there(const char *path) { return radio_managed() && access(path, F_OK) == 0; }

/* old with these key=value lines in place of its own for the same keys; all other lines stay. The length, or -1. */
static inline long radio_conf_merge(char *out, size_t cap, const char *old, const char *const (*kv)[2], int n) {
    size_t used = 0;
    for (int i = 0; i < n; i++) {
        const int k = snprintf(out + used, cap - used, "%s=%s\n", kv[i][0], kv[i][1]);
        if (k < 0 || (size_t)k >= cap - used) return -1;
        used += (size_t)k;
    }
    for (const char *p = old; *p;) {
        const size_t len = strcspn(p, "\n");
        int ours = len == 0;
        for (int i = 0; i < n && !ours; i++) {
            const size_t k = strlen(kv[i][0]);
            ours = len > k && !strncmp(p, kv[i][0], k) && p[k] == '=';
        }
        if (!ours) {
            if (used + len + 2 > cap) return -1;
            memcpy(out + used, p, len);
            used += len;
            out[used++] = '\n';
        }
        p += len + (p[len] == '\n');
    }
    if (used >= cap) return -1;
    out[used] = 0;
    return (long)used;
}

/* The same for a file; one that cannot be read whole is left alone. 0, or -1. */
static inline int radio_conf_set(const char *path, const char *const (*kv)[2], int n) {
    char old[8192], out[8704], tmp[512];
    if (radio_read(path, old, sizeof old) < 0) {
        if (access(path, F_OK) == 0 || errno != ENOENT) return -1;
        old[0] = 0;
    }
    const long len = radio_conf_merge(out, sizeof out, old, kv, n);
    if (len < 0 || snprintf(tmp, sizeof tmp, "%s.want", path) >= (int)sizeof tmp) return -1;
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    const int whole = write(fd, out, (size_t)len) == len;
    if (close(fd) == 0 && whole && rename(tmp, path) == 0) return 0;
    (void)unlink(tmp);
    return -1;
}

#endif /* RADIO_OBEY_H */
