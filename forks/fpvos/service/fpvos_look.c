/*
 * fpvos_look.c — a look for the paired air unit: who watches the one that listens (fpvos_probe.h).
 *
 * Whatever happens to the child, the radio is DJI's again afterwards, and there is an answer. If this process is killed too, the preload does the
 * first (preload/guard.c), and no answer means a failure.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "fpvos_probe.h"

#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#ifdef __linux__
#include <sys/prctl.h>
#endif

#include "fpvos_by_home.h"
#include "fpvos_channels.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"
#include "tg_fpvos_contract.h"

#define POLL_US 100000u

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int there(const char *name) {
    char path[320];
    return fpvos_run_file(path, sizeof path, name) != 0 || access(path, F_OK) == 0;
}

const char *fpvos_look_refused(void) { return there(TG_FPVOS_FLYING_FILE) ? "an O4 aircraft is armed" : fpvos_home_lets(fpvos_run_root(), 1) ? NULL : FPVOS_BY_HOME_WHY; }

int fpvos_look_answer(unsigned seq, int end, const fpvos_probe_ear *e, int channel, int mhz, int64_t now_ms, int listened_ms) {
    char text[FPVOS_PROBE_TEXT], boot[64] = "", path[320], part[340];
    FILE *f = fopen("/proc/sys/kernel/random/boot_id", "re");
    if (f) {
        if (!fgets(boot, sizeof boot, f)) boot[0] = 0;
        fclose(f);
        boot[strcspn(boot, "\n")] = 0;
    }
    const int n = fpvos_probe_say(text, boot, seq, end, e, channel, mhz, now_ms, listened_ms);
    if (!n || fpvos_run_file(path, sizeof path, TG_FPVOS_SEEN_FILE) != 0) return -1;
    snprintf(part, sizeof part, "%s.new", path);
    f = fopen(part, "we");
    if (!f) return -1;
    const int whole = fwrite(text, 1u, (size_t)n, f) == (size_t)n;
    if (fclose(f) == 0 && whole && rename(part, path) == 0) return 0;
    (void)unlink(part);
    return -1;
}

static pid_t child_start(const char *data, int channel, unsigned seq) {
    char d[360], c[24], s[24];
    snprintf(d, sizeof d, "--data=%s", data);
    snprintf(c, sizeof c, "--channel=%d", channel);
    snprintf(s, sizeof s, "--seq=%u", seq);
    char *argv[] = { (char *)"fpvos_view", (char *)"probe", (char *)"--session", d, c, s, NULL };
    fflush(stdout);
    const pid_t parent = getpid(), pid = fork();
    if (pid == 0) {
#ifdef __linux__
        (void)prctl(PR_SET_PDEATHSIG, SIGTERM); /* it must not go on without us */
#endif
        if (getppid() != parent) _exit(FPVOS_END_STOPPED);
        execv("/proc/self/exe", argv);
        _exit(127);
    }
    return pid;
}

/* Until it has ended. 1: we were told to stop before it had an answer */
static int child_wait(pid_t pid) {
    const int64_t began = mono_ms();
    int64_t told = 0, answer_at = 0;
    int stopped = 0, killed = 0;
    for (;;) {
        int st;
        const pid_t p = waitpid(pid, &st, WNOHANG);
        if (p == pid) {
            if (!WIFEXITED(st) || WEXITSTATUS(st)) printf("look: the listener ended with %d\n", WIFEXITED(st) ? WEXITSTATUS(st) : -WTERMSIG(st));
            return stopped;
        }
        if (p < 0 && errno != EINTR) return stopped;
        usleep(POLL_US);
        const int64_t now = mono_ms();
        if (!answer_at && there(TG_FPVOS_SEEN_FILE)) answer_at = now; /* it is written before DJI's firmware is put back */
        if (there(TG_FPVOS_LEAVE_FILE)) g_stop = 1;
        if (g_stop && !answer_at) stopped = 1;
        if (!told && (g_stop || (!answer_at && now - began >= FPVOS_LOOK_TERM_MS))) {
            told = now;
            kill(pid, SIGTERM);
        }
        const int hangs = answer_at ? now - answer_at >= FPVOS_LOOK_STOCK_MS
                                    : now - began >= FPVOS_LOOK_KILL_MS || (told && now - told >= FPVOS_LOOK_QUIT_MS);
        if (hangs && !killed) {
            printf("look: the listener hangs: killed\n");
            killed = 1;
            kill(pid, SIGKILL);
        }
    }
}

/* The lock is held. The exit code */
int cmd_look(int argc, char **argv) {
    const fpvos_probe_ear nobody = { 0 };
    const char *data = NULL;
    char path[320], leave[320];
    int channel = -1, stopped = 0;
    unsigned seq = 0;
    for (int i = 2; i < argc; i++) {
        if (!strncmp(argv[i], "--data=", 7)) data = argv[i] + 7;
        else if (!strncmp(argv[i], "--channel=", 10)) channel = atoi(argv[i] + 10);
        else if (!strncmp(argv[i], "--seq=", 6)) seq = (unsigned)strtoul(argv[i] + 6, NULL, 10);
    }
    const int row = fpvos_ch_row(channel);
    if (!data || row < 0 || fpvos_run_file(path, sizeof path, TG_FPVOS_SEEN_FILE) != 0) {
        fprintf(stderr, "usage: fpvos_view look --data=DIR --channel=N --seq=N\n");
        return 2;
    }
    char lock[320];
    FILE *f = fpvos_run_file(lock, sizeof lock, TG_FPVOS_LOCK_FILE) == 0 ? fopen(lock, "we") : NULL;
    if (f) { /* else DJI's UI takes it for a session, and shows nothing of its own link meanwhile */
        (void)fputs(FPVOS_LOCK_LOOKS "\n", f);
        (void)fclose(f);
    }
    (void)unlink(path); /* an earlier look's */
    if (fpvos_run_file(leave, sizeof leave, TG_FPVOS_LEAVE_FILE) == 0) (void)unlink(leave);
    /* A killed session's: the preload puts it back once we have ended */
    const char *why = there(TG_FPVOS_RADIO_FILE) ? "DJI's radio is not back yet" : fpvos_look_refused();
    if (why) printf("look: not now: %s\n", why);
    else {
        const pid_t pid = child_start(data, channel, seq);
        if (pid < 0) printf("look: fork: %s\n", strerror(errno));
        else stopped = child_wait(pid);
    }
    /* A child that crashed or was killed left our firmware on the radio. Refused: nothing is touched, whatever a note says */
    const int stuck = !why && there(TG_FPVOS_RADIO_FILE) && fpvos_radio_stock() != 0;
    if (stuck) printf("look: DJI's radio firmware did not come back: restart the goggles\n");
    if (!there(TG_FPVOS_SEEN_FILE) &&
        fpvos_look_answer(seq, stopped ? FPVOS_PROBE_STOPPED : FPVOS_PROBE_FAILED, &nobody, channel, FPVOS_CH[row].mhz, 0, 0) != 0)
        printf("look: the answer cannot be written: %s\n", strerror(errno));
    return stuck || why ? 1 : 0;
}
