/*
 * fpvos_held_session.c: a real session process, cmd_session(), with a stand-in for the receiver and the radio. For tests that choose a power or a
 * bandwidth over the session's socket (include/fpvos_power_ask.h). Linux only: /proc/self/exe.
 *
 *   TG_RUN_ROOT=<run> TG_DATA_DIR=<own> FPVOS_SETTINGS=<page> fpvos_held_session session      until SIGTERM
 *
 * <run>/fpvos has to be there. The stand-in does what <run>/receiver says, a file with one of
 *   linked 0a1b2c3d     linked to this air unit
 *   lost                to none
 *   anew                it ends as after a loss, and the session starts the next one (the file goes, the next one is never linked)
 *   crash               the same by a signal
 * No such file: its place is taken by
 *   fpvos_held_session receiver <country>       the receiver's rules (include/fpvos_power_use.h), for as long as the session runs. It prints "ready", then
 *                                               answers each line on stdin with one:
 *     link <address> <mW>    linked to this unit, which says that it has this power                          ok
 *     loss                                                                                                   ok
 *     region <country>                                                                                       ok
 *     limit <address> <mW>   its own menu lowers. 0: the session has said "taken"                            ok
 *     used                   what the unit sends with now, 0: not linked. And the bandwidth                  used <mW> <MHz>
 *
 * The stand-in writes what it has from the session to <run>/word, at each change:
 *   <its process> <valid 0/1> <address> <mW> <MHz> <0 never, 1 saving, 2 saved, 3 not saved>
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dirent.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_power_keep.h"
#include "fpvos_power_use.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"

volatile sig_atomic_t g_stop;
static void on_signal(int s) { (void)s; g_stop = 1; }
const char *fpvos_run_root(void) { return getenv("TG_RUN_ROOT"); }
int s2_radio_load_volatile(const s2_load_plan *p, const volatile int *stop) { (void)p; (void)stop; return 0; }
int s2_radio_stock(int wait) { (void)wait; return 0; }

static void run_put(const char *name, const char *text) {
    char p[300], q[310];
    snprintf(p, sizeof p, "%s/%s", fpvos_run_root(), name);
    snprintf(q, sizeof q, "%s.new", p);
    FILE *f = fopen(q, "w");
    if (f && fputs(text, f) >= 0 && fclose(f) == 0) (void)rename(q, p);
}

/* What it was given that it should not have: the session's sockets, pipes and memory */
static int fds_too_many(void) {
    int n = 0;
    DIR *d = opendir("/proc/self/fd");
    for (struct dirent *e; d && (e = readdir(d));) {
        char p[300], to[200] = "";
        snprintf(p, sizeof p, "/proc/self/fd/%s", e->d_name);
        if (atoi(e->d_name) > 2 && readlink(p, to, sizeof to - 1) > 0) n += strstr(to, "socket:") || strstr(to, "pipe:") || strstr(to, "memfd:");
    }
    if (d) (void)closedir(d);
    return n;
}

static int stand_in(int argc, char **argv) {
    fpvos_keep_words w = { 0 };
    char path[300], last[100] = "";
    for (int i = 2; i < argc; i++) if (!strncmp(argv[i], "--held=", 7)) (void)fpvos_keep_open(&w, argv[i] + 7);
    snprintf(path, sizeof path, "%s/receiver", fpvos_run_root());
    for (int i = 2; i < argc; i++)
        if (!strncmp(argv[i], "--held=", 7)) snprintf(last, sizeof last, "%d %s\n", (int)getppid(), argv[i] + 7), run_put("words", last);
    last[0] = 0;
    if (fds_too_many()) run_put("too_many", "1\n");
    while (!g_stop) {
        char does[64] = "", is[100], unit[9];
        unsigned a[4];
        const int fd = open(path, O_RDONLY);
        const ssize_t n = fd >= 0 ? read(fd, does, sizeof does - 1) : 0;
        if (fd >= 0) close(fd);
        does[n > 0 ? n : 0] = 0;
        const int links = sscanf(does, "linked %2x%2x%2x%2x", &a[0], &a[1], &a[2], &a[3]) == 4;
        const uint8_t air[4] = { (uint8_t)a[0], (uint8_t)a[1], (uint8_t)a[2], (uint8_t)a[3] };
        if (links || !strncmp(does, "lost", 4)) fpvos_keep_linked(&w, links ? air : NULL); /* what one that ended had said stays, as after a crash */
        if (!strncmp(does, "anew", 4) || !strncmp(does, "crash", 5)) {
            (void)unlink(path);
            if (does[0] == 'a') return FPVOS_END_LOST;
            signal(SIGSEGV, SIG_DFL);
            raise(SIGSEGV);
        }
        const fpvos_held_word h = fpvos_keep_held(&w);
        fpvos_unit_name(h.air, unit);
        snprintf(is, sizeof is, "%d %d %s %d %d %d\n", (int)getpid(), h.valid, unit, h.mw, h.mhz, h.kept);
        if (strcmp(is, last)) run_put("word", is);
        strcpy(last, is);
        usleep(2000);
    }
    return 0;
}

#ifndef FPVOS_HELD_SESSION_PART
static uint64_t now_us(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u; }

/* The two words of the session that runs, as its receiver has them */
static int words_open(fpvos_keep_words *w) {
    char path[300], arg[40];
    int pid, a, b;
    snprintf(path, sizeof path, "%s/words", fpvos_run_root());
    FILE *f = fopen(path, "r");
    const int n = f ? fscanf(f, "%d %d,%d", &pid, &a, &b) : 0;
    if (f) fclose(f);
    if (n != 3) return -1;
    snprintf(path, sizeof path, "/proc/%d/fd/%d", pid, a);
    const int held = open(path, O_RDONLY | O_CLOEXEC);
    snprintf(path, sizeof path, "/proc/%d/fd/%d", pid, b);
    const int linked = open(path, O_RDWR | O_CLOEXEC);
    snprintf(arg, sizeof arg, "%d,%d", held, linked);
    return fpvos_keep_open(w, arg);
}

static int receiver(const char *cc) {
    fpvos_keep_words w = { 0 };
    static fpvos_use u;
    fpvos_region r = fpvos_region_of(cc);
    char l[100], c[8];
    unsigned a[4];
    int mw, has = 0, tries = 0;
    while (words_open(&w) != 0) {
        if (++tries > 1000) return 3;
        usleep(5000);
    }
    fpvos_keep_linked(&w, NULL);
    setvbuf(stdout, NULL, _IOLBF, 0);
    puts("ready");
    while (fgets(l, sizeof l, stdin)) {
        uint8_t air[4] = { 0 };
        const int is = sscanf(l, "%*s %2x%2x%2x%2x %d", &a[0], &a[1], &a[2], &a[3], &mw) == 5;
        for (int i = 0; is && i < 4; i++) air[i] = (uint8_t)a[i];
        const fpvos_held_word h = fpvos_keep_held(&w);
        if (!strncmp(l, "link ", 5) && is) {
            fpvos_use_link(&u, air, now_us());
            fpvos_keep_linked(&w, air);
            has = mw;
        } else if (!strncmp(l, "loss", 4)) {
            fpvos_use_link(&u, NULL, now_us());
            fpvos_keep_linked(&w, NULL);
        } else if (!strncmp(l, "limit ", 6) && is) {
            if (mw) fpvos_use_lower(&u, air, mw);
            else fpvos_use_taken(&u, air);
        } else if (sscanf(l, "region %7s", c) == 1) {
            r = fpvos_region_of(c);
        } else if (!strncmp(l, "used", 4)) {
            const int asks = fpvos_use_power(&u, &h, has, &r, now_us());
            printf("used %d %d\n", !u.linked ? 0 : asks ? asks : has, fpvos_held_width(&h));
            continue;
        } else {
            puts("?");
            continue;
        }
        puts("ok");
    }
    return 0;
}

int main(int argc, char **argv) {
    signal(SIGTERM, on_signal);
    if (argc > 1 && !strcmp(argv[1], "join")) return stand_in(argc, argv);
    if (argc > 1 && !strcmp(argv[1], "session")) return cmd_session(argc, argv);
    if (argc > 2 && !strcmp(argv[1], "receiver")) return receiver(argv[2]);
    fprintf(stderr, "usage: fpvos_held_session session | receiver <country>\n");
    return 2;
}
#endif
