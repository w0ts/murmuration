/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* radio_listener.h on real programs, on Linux. gcc -std=gnu11 -D_GNU_SOURCE -Wall -Wextra -Werror -Iinclude -Igen -DRADIO_ROOT='"/tmp/listener"'
 * -DRADIO_HOME_DIR='"/tmp/listener/home"' -o t test/radio_listener_test.c && ./t */
#undef NDEBUG
#include <assert.h>
#include <sys/file.h>
#include <sys/wait.h>
#include "radio_listener.h"
#include "radio_unhang.h"

#define LOCK "/tmp/radio_listener_lock"
#define LISTENS "/vendor/tinkerglass/current/mods/listener/bin/tg_listen"
#define SAYS "/tmp/radio_listener_says"

static int hold(void) {
    const int lock = open(LOCK, O_CREAT | O_RDWR, 0600);
    if (lock < 0 || flock(lock, LOCK_EX | LOCK_NB) != 0 || write(STDOUT_FILENO, "r", 1) != 1) return 9;
    for (;;) pause();
}

/* A session was killed, its receiver has the lock still, and its number is another program's by now: here the same process, which lets
 * go of the lock and becomes the other program. The kernel names it as the holder all the same */
static int leaves(void) {
    const int lock = open(LOCK, O_CREAT | O_RDWR | O_CLOEXEC, 0600);
    if (lock < 0 || flock(lock, LOCK_EX | LOCK_NB) != 0) return 9;
    if (fork() == 0) for (;;) pause();
    execl("/proc/self/exe", LISTENS, "looks", (char *)NULL);
    return 9;
}
/* It has the file open, as one that is just looking, and not the lock */
static int looks(void) {
    if (open(LOCK, O_RDONLY) < 0 || write(STDOUT_FILENO, "r", 1) != 1) return 9;
    for (;;) pause();
}

static pid_t start_as(const char *name, const char *what) {
    int up[2];
    char c;
    assert(pipe(up) == 0);
    const pid_t p = fork();
    if (p == 0) {
        if (dup2(up[1], STDOUT_FILENO) < 0) _exit(9);
        (void)setpgid(0, 0);
        execl("/proc/self/exe", name, what, (char *)NULL);
        _exit(9);
    }
    assert(read(up[0], &c, 1) == 1);
    close(up[0]);
    close(up[1]);
    return p;
}

static pid_t start(const char *name) { return start_as(name, "hold"); }

static void end(pid_t p) {
    kill(-p, SIGKILL);
    assert(waitpid(p, NULL, 0) == p);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "hold")) return hold();
    if (argc > 1 && !strcmp(argv[1], "leaves")) return leaves();
    if (argc > 1 && !strcmp(argv[1], "looks")) return looks();
    char boot[64], said[100], want[100];
    assert(!radio_session_held(LOCK));
    pid_t p = start("/vendor/tinkerglass/current/mods/fpvos/bin/fpvos_view");
    assert(fpvos_lock_held(LOCK) && radio_session_held(LOCK));
    end(p);
    p = start(LISTENS);
    assert(fpvos_lock_held(LOCK) && !radio_session_held(LOCK));         /* restore_step() waits for it, nobody else sees it */
    end(p);
    while (fpvos_lock_held(LOCK)) usleep(1000);
    static const char *const others[] = { "/data/tg_listen/fpvos_view", "tg_listener", "fpvos_view tg_listen", "" };
    for (size_t i = 0; i < sizeof others / sizeof others[0]; i++) {
        p = start(others[i]);
        assert(radio_session_held(LOCK));
        end(p);
    }
    p = start_as("/vendor/tinkerglass/current/mods/fpvos/bin/fpvos_view", "leaves");
    assert(radio_lock_holder(LOCK) == p && radio_unhang_holder(LOCK, "tg_listen") == p);        /* what it looks like */
    assert(radio_session_held(LOCK));                                                           /* and what it is */
    end(p);
    while (fpvos_lock_held(LOCK)) usleep(1000);
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    snprintf(want, sizeof want, "boot=%s\npid=%d\n", boot, (int)getpid());
    assert(boot[0] && radio_listener_say(SAYS) == 0 && radio_read(SAYS, said, sizeof said) > 0 && !strcmp(said, want));
    unlink(SAYS);
    unlink(LOCK);
    puts("radio_listener: ok");
    return 0;
}
