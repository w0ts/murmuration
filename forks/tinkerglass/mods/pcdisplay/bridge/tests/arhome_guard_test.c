/* SPDX-License-Identifier: AGPL-3.0-or-later
 * The guard restores dji_arhome after the bridge was killed, and only when the bridge had switched it off. */
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>

#include "arhome_guard.h"

static const char *g_note;
static void restore(void) { close(open(g_note, O_WRONLY | O_CREAT, 0644)); }

/* A bridge that says `words` and then is killed with its whole group, or ends by itself */
static int restored(const char *self, const char *words, int killed) {
    int ready[2], status;
    char c;
    unlink(g_note);
    if (pipe(ready) != 0) return -1;
    const pid_t bridge = fork();
    if (bridge == 0) {
        setpgid(0, 0);
        if (arhome_guard_start(self, g_note, restore) != 0) _exit(1);
        for (; *words; words++) if (arhome_guard_say(*words) != 0) _exit(1);
        if (write(ready[1], "r", 1) != 1) _exit(1);
        if (killed) pause();
        _exit(0);
    }
    if (read(ready[0], &c, 1) != 1) return -1;
    if (killed) kill(-bridge, SIGKILL);
    waitpid(bridge, &status, 0);
    close(ready[1]);
    while (read(ready[0], &c, 1) > 0) {}        /* a guard started as a copy closed its side at the beginning */
    close(ready[0]);
    for (int i = 0; i < 50; i++) {
        if (access(g_note, F_OK) == 0) return 1;
        usleep(10000);
    }
    return 0;
}

/* As tgd does it: both are told to end, the bridge hangs, and 3 s later both are killed. 1: restored before that */
static int restored_when_told(const char *self, const char *words) {
    int ready[2];
    pid_t guard;
    unlink(g_note);
    if (pipe(ready) != 0) return -1;
    const pid_t bridge = fork();
    if (bridge == 0) {
        if (arhome_guard_start(self, g_note, restore) != 0) _exit(1);
        for (; *words; words++) if (arhome_guard_say(*words) != 0) _exit(1);
        signal(SIGTERM, SIG_IGN);
        if (write(ready[1], &g_arhome_guard_pid, sizeof guard) != sizeof guard) _exit(1);
        for (;;) pause();
    }
    if (read(ready[0], &guard, sizeof guard) != sizeof guard) return -1;
    kill(bridge, SIGTERM);
    kill(guard, SIGTERM);
    poll(NULL, 0, 1000);
    const int early = access(g_note, F_OK) == 0;        /* the bridge still has its time to end in order */
    poll(NULL, 0, 1700);
    const int done = access(g_note, F_OK) == 0;
    kill(bridge, SIGKILL);
    waitpid(bridge, NULL, 0);
    close(ready[0]);
    close(ready[1]);
    return early ? -2 : done;
}

#define CHECK(what, is) do { const int r = (is); if (r != 1) { fprintf(stderr, "FAILED (%d): %s\n", r, what); return 1; } } while (0)

int main(int argc, char **argv) {
    extern char **environ;
    if (argc == 2) {                            /* started as the guard: the note is the argument */
        g_note = argv[1];
        if (*environ) return 1;                 /* nothing of the bridge's may be left in it */
        if (arhome_guard_wait(0)) restore();
        return 0;
    }
    char note[] = "/tmp/arhome-guard-XXXXXX";
    close(mkstemp(note));
    g_note = note;
    const char *const how[] = { argv[0], "/nowhere" };          /* its own file, and the copy when that cannot start */
    for (int i = 0; i < 2; i++) {
        CHECK("killed while off: restored", restored(how[i], "c", 1));
        CHECK("off again after a restore", restored(how[i], "cbc", 1));
        CHECK("restored already: left alone", !restored(how[i], "cb", 1));
        CHECK("never changed: left alone", !restored(how[i], "", 1));
        CHECK("told to end, and the bridge hangs: restored", restored_when_told(how[i], "c"));
        CHECK("told to end, nothing to restore", !restored_when_told(how[i], "cb"));
        CHECK("an orderly end: left alone", !restored(how[i], "cb", 0));
    }
    unlink(note);
    puts("arhome_guard: ok");
    return 0;
}
