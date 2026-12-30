/*
 * fpvos_look.c — a look for the paired air unit: who watches the one that listens (fpvos_probe.h).
 *
 * Whatever happens to the child, the radio is DJI's again afterwards, and there is an answer. If this process is killed too,
 * the preload does the first (preload/guard.c) and the home screen takes no answer for a failure.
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

#include "fpvos_channels.h"
#include "fpvos_home.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"
#include "tg_dji.h"
#include "tg_oom.h"

#define POLL_MS   100
#define FILE_SEEN RADIO_ROOT "/run/radio/seen"
#define FILE_DJI  RADIO_ROOT "/run/radio/dji"
#define FILE_ANSWERED RADIO_ROOT "/run/radio/answered" /* Home: the loss that the user has answered for (its ui/ground.h) */

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int is_look(const radio_want *w) { return !strcmp(w->source, FPVOS_HOME_ME) && !strcmp(w->channel, RADIO_PROBE); }

int fpvos_look_wanted(void) {
    if (!radio_managed()) return 0;
    const radio_want w = radio_wanted_now();
    return is_look(&w);
}

/* A number of the file; `none` when it is not there or is no number */
static int number(const char *text, const char *key, int none) {
    char v[16], *end;
    if (!radio_field(text, key, v, sizeof v) || !v[0]) return none;
    const long n = strtol(v, &end, 10);
    return *end ? none : (int)n;
}

/* The user said that all DJI aircraft are disarmed, after this loss. 0: they did not */
static int answered_loss(const char *boot) {
    char text[128], by[64];
    if (radio_read(FILE_ANSWERED, text, sizeof text) <= 0 || !radio_field(text, "boot", by, sizeof by) || strcmp(by, boot)) return 0;
    return number(text, "lost", 0);
}

const char *fpvos_look_refused(void) {
    static const char unknown[] = "DJI drone status unknown";
    char text[320], by[64], boot[64];
    if (access(RADIO_ROOT "/" RADIO_FLYING_FILE, F_OK) == 0) return "Not available: drone armed";
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (!boot[0] || radio_read(FILE_DJI, text, sizeof text) <= 0) return unknown;
    (void)tg_dji_weigh(text, tg_dji_now_ms()); /* an old word may warn, never clear */
    if (!radio_field(text, "boot", by, sizeof by) || strcmp(by, boot)) return unknown;
    const int pid = number(text, "pid", 0), linked = number(text, "linked", -1), lost = number(text, "lost", -1);
    if (pid <= 0 || (kill(pid, 0) != 0 && errno != EPERM)) return unknown; /* DJI's UI has ended: what it said is old */
    if (linked == 1) return "Not available: DJI drone connected";
    if (linked != 0 || lost < 0) return unknown;
    return lost && lost != answered_loss(boot) ? "DJI drone: connection lost" : NULL;
}

int fpvos_look_answer(unsigned seq, int end, const fpvos_probe_ear *e, int channel, int mhz, int64_t now_ms, int listened_ms) {
    char text[FPVOS_PROBE_TEXT], boot[64];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (!fpvos_probe_say(text, boot, seq, end, e, channel, mhz, now_ms, listened_ms)) return -1;
    return radio_text_store(FILE_SEEN, text);
}

/* The child's answer is there: it writes it whole, before it puts DJI's firmware back */
static int answered(void) { return access(FILE_SEEN, F_OK) == 0; }

static pid_t child_start(const char *assets, int channel, unsigned seq) {
    char a[360], c[24], s[24];
    snprintf(a, sizeof a, "--assets=%s", assets);
    snprintf(c, sizeof c, "--channel=%d", channel);
    snprintf(s, sizeof s, "--seq=%u", seq);
    char *argv[] = { (char *)"fpvos_view", (char *)"probe", (char *)"--session", a, c, s, NULL };
    fflush(stdout);
    const pid_t parent = getpid(), pid = fork();
    if (pid == 0) {
#ifdef __linux__
        (void)prctl(PR_SET_PDEATHSIG, SIGTERM); /* it must not go on without us */
#endif
        if (getppid() != parent) _exit(FPVOS_END_STOPPED);
        tg_oom_raise(TG_OOM_RECEIVER);
        execv("/proc/self/exe", argv);
        _exit(127);
    }
    return pid;
}

/* Until it has ended. 1: it was told to stop, by the home screen or by a signal */
static int child_wait(pid_t pid, unsigned seq) {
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
        usleep(POLL_MS * 1000u);
        const int64_t now = mono_ms();
        const radio_want w = radio_wanted_now();
        if (fpvos_session_left() || !is_look(&w) || w.seq != seq) g_stop = 1;
        if (!answer_at && answered()) answer_at = now;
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

int fpvos_look(const char *assets) {
    const radio_want w = radio_wanted_now();
    const fpvos_probe_ear nobody = { 0 };
    int channel = fpvos_ch_fixed(assets);
    for (int i = 0; i < FPVOS_NCH; i++) if (FPVOS_CH[i].mhz == w.mhz) channel = FPVOS_CH[i].index;
    const int mhz = FPVOS_CH[fpvos_ch_row(channel)].mhz;
    if (!is_look(&w)) return 0; /* taken back while we started */
    (void)unlink(FILE_SEEN);    /* an earlier look's */

    int stopped = 0;
    const char *why = fpvos_look_refused();
    if (!why && fpvos_radio_taken()) why = "DJI's radio is not back yet"; /* a killed session's: the preload puts it back once we have ended */
    if (why) {
        printf("look: not now: %s\n", why);
        if (radio_why_say(FPVOS_HOME_ME, why) != 0) printf("look: the home screen cannot be told why: %s\n", strerror(errno));
    } else {
        const pid_t pid = child_start(assets, channel, w.seq);
        if (pid < 0) printf("look: fork: %s\n", strerror(errno));
        else stopped = child_wait(pid, w.seq);
    }
    /* A child that crashed or was killed left our firmware on the radio. Refused: nothing is touched, whatever a note says. With an
     * aircraft on DJI's link a reset would cut its control */
    const int stuck = !why && fpvos_radio_taken() && fpvos_radio_stock() != 0;
    if (stuck) printf("look: DJI's radio firmware did not come back: restart the goggles\n");
    if (!answered() && fpvos_look_answer(w.seq, stopped ? FPVOS_PROBE_STOPPED : FPVOS_PROBE_FAILED, &nobody, channel, mhz, 0, 0) != 0)
        printf("look: no answer for the home screen: %s\n", strerror(errno));
    printf("look: ended\n");
    return stuck || why ? 1 : 0;
}
