/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* radio_hung.h on real programs.  gcc -std=gnu11 -Wall -Wextra -Werror -I<the header's folder> -o t test/radio_hung_test.c && ./t */
#undef NDEBUG
#include <assert.h>
#include <sys/wait.h>
#include "radio_hung.h"

#define NOTE "/tmp/radio_hung_note"
static int rounds(radio_hung *h, long pid, int n) {
    int r = 0;
    while (n--) { usleep(20000); r = radio_hung_rounds(h, pid); }
    return r;
}
static pid_t loop(void) {
    const pid_t p = fork();
    if (p == 0) for (;;) usleep(5000);
    return p;
}

int main(void) {
    radio_hung h = { .pid = 0 };
    const pid_t p = loop();
    assert(p > 0 && leftover_note(NOTE, p) == 0 && radio_noted(NOTE) == p);
    assert(rounds(&h, p, 20) == 0);                     /* it runs */
    kill(p, SIGSTOP);
    rounds(&h, p, 2);
    assert(rounds(&h, p, 20) >= 20);                    /* it hangs */
    kill(p, SIGCONT);
    assert(rounds(&h, p, 3) == 0);                      /* it was only a moment */
    assert(!radio_orphan(p));
    kill(p, SIGSTOP);
    assert(leftover_end(NOTE, 100, 2000, NULL) == LEFTOVER_KILLED && access(NOTE, F_OK) != 0);
    waitpid(p, NULL, 0);
    assert(radio_hung_rounds(&h, p) == 0 && radio_noted(NOTE) == 0);

    /* the one that started it is gone */
    int up[2];
    long child = 0;
    assert(pipe(up) == 0);
    const pid_t mid = fork();
    if (mid == 0) {
        child = loop();
        assert(leftover_note(NOTE, child) == 0 && write(up[1], &child, sizeof child) == sizeof child);
        pause();
    }
    assert(read(up[0], &child, sizeof child) == sizeof child && radio_noted(NOTE) == child && !radio_orphan(child));
    kill(mid, SIGKILL);
    waitpid(mid, NULL, 0);
    usleep(50000);
    /* its parent is now process 1, or this test where that adopts: only another program counts */
    char one[300] = "", me[300] = "";
    (void)leftover_exe(1, one, sizeof one);
    (void)leftover_exe(getpid(), me, sizeof me);
    if (strcmp(one, me)) assert(radio_orphan(child));
    assert(leftover_end(NOTE, 500, 2000, NULL) == LEFTOVER_ENDED);
    puts("radio_hung_test: all ok");
    return 0;
}
