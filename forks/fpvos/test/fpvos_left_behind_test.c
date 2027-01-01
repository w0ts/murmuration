/*
 * fpvos_left_behind_test.c: the radio's note after a flat battery, and a receiver that hangs when its session is gone.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <time.h>

#include "fpvos_left_behind.h"

static unsigned g_by;
static void on_term(int sig) { (void)sig; fpvos_end_by(g_by); }

/* The signal that ended one that hears SIGTERM and goes on; 0: it still ran after `ms`. asks: how often it is told */
static int hangs(unsigned by, int asks, int ms) {
    int up[2], st;
    char b;
    assert(pipe(up) == 0);
    const pid_t pid = fork();
    assert(pid >= 0);
    if (pid == 0) {
        g_by = by;
        (void)signal(SIGTERM, on_term);
        if (write(up[1], "u", 1u) != 1) _exit(1);
        for (;;) pause();
    }
    assert(read(up[0], &b, 1u) == 1 && close(up[0]) == 0 && close(up[1]) == 0);
    const struct timespec step = { .tv_nsec = 10000000 };
    for (int t = 0; t < ms; t += 10) {
        if (t % 500 == 0 && asks-- > 0) assert(kill(pid, SIGTERM) == 0);
        if (waitpid(pid, &st, WNOHANG) == pid) return WIFSIGNALED(st) ? WTERMSIG(st) : -1;
        nanosleep(&step, NULL);
    }
    assert(kill(pid, SIGKILL) == 0 && waitpid(pid, &st, 0) == pid);
    return 0;
}

static int note(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
    return fpvos_note_holds(path, "this\n");
}

int main(void) {
    char path[] = "/tmp/fpvos_left_XXXXXX";
    const int fd = mkstemp(path);
    assert(fd >= 0 && close(fd) == 0);
    assert(note(path, "this\n") == 1 && note(path, "another\n") == 0 && note(path, "") == 0 && note(path, "th") == 0);
    assert(unlink(path) == 0 && fpvos_note_holds(path, "this\n") == -1);

    /* no room for a new note: a killed receiver's of this start still holds, and counts as written now (guard.c). No other does */
    const struct timespec old[2] = { { .tv_sec = 1000 }, { .tv_sec = 1000 } };
    struct stat st;
    assert(note(path, "this\n") == 1 && utimensat(AT_FDCWD, path, old, 0) == 0 && fpvos_note_again(path, "this\n") == 0);
    assert(stat(path, &st) == 0 && st.st_mtime > 1000 && fpvos_note_holds(path, "this\n") == 1);
    static const char *const k_not[] = { "another\n", "", "this" };
    for (size_t i = 0; i < sizeof k_not / sizeof k_not[0]; i++) {
        (void)note(path, k_not[i]);
        errno = ENOSPC;
        assert(fpvos_note_again(path, "this\n") != 0 && errno == ENOSPC); /* why there is no new one is what is told */
    }
    errno = ENOSPC;
    assert(unlink(path) == 0 && fpvos_note_again(path, "this\n") != 0 && errno == ENOSPC && access(path, F_OK) != 0);

    /* the last moment one may have been flying: of this start of the goggles, and never one to come */
    assert(fpvos_may_fly_note(path, "this\n", 7000000u) == 0);
    assert(fpvos_may_fly_noted(path, "this\n", 60000000u) == 7000000u + FPVOS_MAY_FLY_EVERY_US);
    assert(fpvos_may_fly_noted(path, "this\n", 8000000u) == 8000000u && !fpvos_may_fly_noted(path, "another\n", 60000000u));
    /* one that is damaged says nothing on when: now */
    static const char *const k_bad[] = { "this\nx\n", "", "this\n", "this", "this\n70000", "this\n7000000\nx", "this\n0\n", "\xff" };
    for (size_t i = 0; i < sizeof k_bad / sizeof k_bad[0]; i++) {
        (void)note(path, k_bad[i]);
        assert(fpvos_may_fly_noted(path, "this\n", 60000000u) == 60000000u);
        assert(fpvos_may_fly_noted(path, "this\n", 190000000u) == 65000000u); /* and that is noted: it does not stay "now" for ever */
    }
    (void)note(path, "x");
    assert(fpvos_may_fly_noted(path, "", 60000000u) == 60000000u && fpvos_may_fly_noted(path, "", 190000000u) == 190000000u); /* which start is not known: nothing to note */
    assert(fpvos_may_fly_note(path, "this\n", 7000000u) == 0 && fpvos_may_fly_unknown(path) == 0 && fpvos_may_fly_noted(path, "this\n", 60000000u) == 60000000u);
    assert(unlink(path) == 0 && !fpvos_may_fly_noted(path, "this\n", 60000000u) && fpvos_may_fly_note("/nowhere/x", "this\n", 1u) != 0);
    assert(symlink(path, path) == 0 && fpvos_may_fly_noted(path, "this\n", 60000000u) == 60000000u && unlink(path) == 0); /* it is there, and cannot be read */
    assert(fpvos_may_fly_noted("/dev/null/x", "this\n", 60000000u) == 60000000u); /* nor written */

    assert(hangs(1u, 1, 5000) == SIGALRM);
    assert(hangs(2u, 9, 5000) == SIGALRM); /* told again: no later for it */
    assert(hangs(0u, 1, 1500) == 0);       /* the session itself: it still has the firmware to put back */
    printf("fpvos_left_behind_test: ok\n");
    return 0;
}
