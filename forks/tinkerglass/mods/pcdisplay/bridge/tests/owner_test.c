/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* owner.h: who gets the lock, and what a launched bridge does with the service's answer. Run as <version>/mods/pcdisplay/bin/x
 * (run.sh): the service's program is a script next to it. */
#include <assert.h>
#include <sys/stat.h>
#include "../owner.h"

static const char *g_lock;

static int lock_open(void) { return open(g_lock, O_RDWR | O_CREAT | O_CLOEXEC, 0666); }

/* A bridge that holds the lock until it is told to end. */
static pid_t holder(const char *owner) {
    int up[2];
    assert(pipe(up) == 0);
    pid_t pid = fork();
    if (pid == 0) {
        if (owner) setenv("TG_OWNER", owner, 1); else unsetenv("TG_OWNER");
        assert(owner_lock(lock_open()) == 0);
        (void)!write(up[1], "", 1);
        for (;;) pause();
    }
    char c;
    assert(read(up[0], &c, 1) == 1);
    close(up[0]); close(up[1]);
    return pid;
}

static int runs(pid_t pid) { return waitpid(pid, NULL, WNOHANG) == 0; }

static void lock_cases(void) {
    static const struct { const char *first, *second; int got; } CASES[] = {
        { NULL, NULL, 1 }, { "AirPlay", NULL, -1 }, { NULL, "AirPlay", -1 }, { "PC display", "AirPlay", -1 },
    };
    for (size_t i = 0; i < sizeof CASES / sizeof *CASES; i++) {
        pid_t first = holder(CASES[i].first);
        if (CASES[i].second) setenv("TG_OWNER", CASES[i].second, 1); else unsetenv("TG_OWNER");
        int fd = lock_open();
        assert(owner_lock(fd) == CASES[i].got);
        close(fd);
        if (CASES[i].got < 0) {
            assert(runs(first));
            kill(first, SIGKILL);
        }
        waitpid(first, NULL, 0);
    }
    /* the name is there for the others, and goes with a shorter text */
    char text[64] = {0}, want[64];
    setenv("TG_OWNER", "PC display", 1);
    int fd = lock_open();
    assert(owner_lock(fd) == 0 && pread(fd, text, sizeof text - 1, 0) > 0);
    snprintf(want, sizeof want, "%d\nPC display\n", (int)getpid());
    assert(!strcmp(text, want));
    unsetenv("TG_OWNER");
    memset(text, 0, sizeof text);
    assert(owner_lock(fd) == 0 && pread(fd, text, sizeof text - 1, 0) > 0);
    assert(atoi(text) == (int)getpid() && !strstr(text, "display"));
    close(fd);
}

/* The number of a bridge that ended long ago is another program's by now: that one is left alone. */
static void stale_case(void) {
    assert(!owner_is_bridge(getpid()));             /* our own number, from before a restart */
    pid_t other = fork();
    if (other == 0) { execlp("sleep", "sleep", "30", (char *)NULL); _exit(127); }
    int fd = lock_open(), up[2];
    assert(pipe(up) == 0);
    pid_t holds = fork();
    if (holds == 0) {
        int own = lock_open();
        assert(flock(own, LOCK_EX) == 0 && ftruncate(own, 0) == 0);
        dprintf(own, "%d\n", (int)other);
        (void)!write(up[1], "", 1);
        for (;;) pause();
    }
    char c;
    assert(read(up[0], &c, 1) == 1);
    poll(NULL, 0, 200);                 /* "sleep" is there by now */
    assert(owner_lock(fd) == -1 && runs(other) && runs(holds));
    kill(other, SIGKILL); kill(holds, SIGKILL);
    waitpid(other, NULL, 0); waitpid(holds, NULL, 0);
    close(fd); close(up[0]); close(up[1]);
}

#ifdef PCDISPLAY_ALONE
enum { NOBODY_THERE = -1 };
#else
enum { NOBODY_THERE = 1 };
#endif

static void ask_cases(const char *log, const char *program) {
    char *args[] = { (char *)"bridge", (char *)"-b", (char *)"-1", NULL };
    static const struct { const char *answer; int got; } CASES[] = { { "0", 0 }, { "1", 1 }, { "3", NOBODY_THERE }, { "127", 127 } };
    for (int shell = 0; shell < 2; shell++) {
        if (shell) unsetenv("TG_LAUNCHED_BY"); else setenv("TG_LAUNCHED_BY", "request", 1);
        for (size_t i = 0; i < sizeof CASES / sizeof *CASES; i++) {
            setenv("ANSWER", CASES[i].answer, 1);
            const int alone = shell && NOBODY_THERE < 0;       /* only that build goes on from a shell unasked */
            assert(owner_ask(3, args, log) == (alone ? -1 : CASES[i].got));
        }
    }
    char text[128] = {0};
    int fd = open(log, O_RDONLY);
    assert(fd >= 0 && read(fd, text, sizeof text - 1) > 0);
    assert(!strcmp(text, OWNER_PAIR " pcdisplay --ask -b -1\n"));
    close(fd);
    setenv("TG_OWNER", "", 1);                       /* no name: not the service's own */
    setenv("TG_LAUNCHED_BY", "request", 1);
    assert(owner_ask(3, args, log) == 127);
    setenv("TG_OWNER", "PC display", 1);
    assert(owner_ask(3, args, log) == -1);
    unsetenv("TG_OWNER");
    /* the services are not there at all */
    assert(unlink(program) == 0);
    assert(owner_ask(3, args, log) == NOBODY_THERE);
}

int main(int argc, char **argv) {
    assert(argc == 4);
    g_lock = argv[1];
    lock_cases();
    stale_case();
    ask_cases(argv[2], argv[3]);
    puts("owner: ok");
    return 0;
}
