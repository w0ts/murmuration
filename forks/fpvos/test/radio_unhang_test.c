/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* radio_unhang.h on real programs. gcc -std=gnu11 -D_GNU_SOURCE -Wall -Wextra -Werror -Iinclude -DRADIO_ROOT='"/tmp/unhang"'
 * -DRADIO_HOME_DIR='"/tmp/unhang/home"' -o t test/radio_unhang_test.c && ./t */
#undef NDEBUG
#include <assert.h>
#include <sys/file.h>
#include <sys/wait.h>
#include "radio_obey.h"
#include "radio_unhang.h"

#define ROUND 250               /* what a round counts for; one takes 10 ms here */
#define LOCK "/tmp/radio_unhang_lock"
static radio_unhang U;
/* Until something is done, or n rounds */
static int step(long pid, int may, int n, int *took) {
    int did = 0, i = 0;
    while (i < n && !did) { usleep(10000); i++; did = radio_unhang_step(&U, pid, may, RADIO_HANGS_SOON_MS, ROUND, NULL); }
    if (took) *took = i;
    return did;
}
static volatile sig_atomic_t told;
static void on_term(int s) { (void)s; told++; }
enum { RUNS, SLEEPS_ON, SLEEPS_ONCE };
static pid_t start(int how) {
    int up[2];
    char c;
    assert(pipe(up) == 0);
    const pid_t p = fork();
    if (p == 0) {
        const int lock = open(LOCK, O_CREAT | O_RDWR, 0600);
        struct sigaction a = { .sa_handler = on_term };
        if (lock < 0 || flock(lock, LOCK_EX | LOCK_NB) != 0 || (how != RUNS && sigaction(SIGTERM, &a, NULL) != 0) || write(up[1], "r", 1) != 1) _exit(9);
        if (how == RUNS) for (;;) usleep(2000);
        do pause(); while (how == SLEEPS_ON);
        _exit(0);
    }
    assert(read(up[0], &c, 1) == 1);
    close(up[0]);
    close(up[1]);
    return p;
}
static int gone(pid_t p) { int st = 0; assert(waitpid(p, &st, 0) == p); return st; }

int main(void) {
    int n, st;
    char me[300], *name;
    assert(leftover_exe(getpid(), me, sizeof me) == 0);
    name = strrchr(me, '/') + 1;

    pid_t p = start(RUNS);                          /* it runs: never */
    assert(radio_unhang_holder(LOCK, name) == p && radio_unhang_holder(LOCK, "another") == 0);
    assert(step(p, 1, 100, NULL) == 0);
    kill(p, SIGSTOP);
    assert(step(p, 0, 100, NULL) == 0);             /* it hangs, and nobody wants it to end */
    assert(step(p, 1, 100, &n) == RADIO_UNHANG_ASKED && n == 1);        /* counted meanwhile */
    assert(step(p, 1, 100, &n) == RADIO_UNHANG_KILLED && n == RADIO_WAKES_MS / ROUND);      /* it does not wake up */
    assert(WTERMSIG(gone(p)) == SIGKILL && step(p, 1, 40, NULL) == 0 && radio_unhang_holder(LOCK, name) == 0);

    p = start(SLEEPS_ONCE);                         /* a wait without an end: the word is enough */
    assert(step(p, 1, 100, &n) == RADIO_UNHANG_ASKED && n >= RADIO_HANGS_SOON_MS / ROUND);
    st = gone(p);
    assert(WIFEXITED(st) && WEXITSTATUS(st) == 0 && step(p, 1, 40, NULL) == 0);

    p = start(SLEEPS_ON);                           /* it wakes up, and waits again: it has the whole time once more */
    assert(step(p, 1, 100, NULL) == RADIO_UNHANG_ASKED);
    assert(step(p, 1, 100, &n) == RADIO_UNHANG_KILLED && n >= RADIO_HANGS_SOON_MS / ROUND);
    assert(WTERMSIG(gone(p)) == SIGKILL);

    p = start(RUNS);                                /* the next one has a count of its own */
    assert(step(p, 1, 100, NULL) == 0);
    kill(p, SIGKILL);
    gone(p);
    unlink(LOCK);
    puts("radio_unhang_test: all ok");
    return 0;
}
