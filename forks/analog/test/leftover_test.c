// SPDX-License-Identifier: AGPL-3.0-or-later
/* view/leftover.h: what is ended, and what never is. Run in a folder of its own. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "../view/leftover.h"
#include <pthread.h>
#include <sys/syscall.h>
#include <sys/wait.h>

static int g_checks, g_fails;
#define CHECK(c) do { g_checks++; if (!(c)) { g_fails++; printf("FAIL %s:%d %s\n", __func__, __LINE__, #c); } } while (0)

static pid_t child(int deaf, const char *program) {
    const pid_t p = fork();
    if (p == 0) {
        if (deaf) signal(SIGTERM, SIG_IGN);     /* goes on over an exec, too */
        if (program) execl(program, program, "60", (char *)NULL);
        for (;;) pause();
    }
    usleep(50000);
    return p;
}
static int gone(pid_t p, int by) { int st; return waitpid(p, &st, WNOHANG) == p && WIFSIGNALED(st) && WTERMSIG(st) == by; }
static int lives(pid_t p) { return waitpid(p, NULL, WNOHANG) == 0 && kill(p, 0) == 0; }
static void away(pid_t p) { kill(p, SIGKILL); waitpid(p, NULL, 0); }
/* The note with one of its words replaced */
static void change(const char *from, const char *to) {
    char b[500], out[600];
    CHECK(leftover_read("note", b, sizeof b) > 0);
    char *at = strstr(b, from);
    CHECK(at != NULL);
    if (!at) return;
    snprintf(out, sizeof out, "%.*s%s%s", (int)(at - b), b, to, at + strlen(from));
    FILE *f = fopen("note", "w");
    fputs(out, f);
    fclose(f);
}

static void ends_ours(void) {
    pid_t p = child(0, NULL);
    CHECK(leftover_note("note", p) == 0 && leftover_end("note", 500, 500, NULL) == LEFTOVER_ENDED && gone(p, SIGTERM) && access("note", F_OK) != 0);
    p = child(1, NULL);
    CHECK(leftover_note("note", p) == 0 && leftover_end("note", 100, 500, NULL) == LEFTOVER_KILLED && gone(p, SIGKILL) && access("note", F_OK) != 0);
    p = child(0, NULL);
    kill(p, SIGSTOP);
    CHECK(leftover_note("note", p) == 0 && leftover_end("note", 100, 500, NULL) == LEFTOVER_KILLED && gone(p, SIGKILL));
}

static void *stays(void *p) { while (pause()) { } return p; }
/* Its first thread is dead, another is not: it is still there, and holds what it had open */
static void dead_but_for_a_thread(void) {
    const pid_t p = fork();
    if (p == 0) {
        pthread_t t;
        signal(SIGTERM, SIG_IGN);
        if (pthread_create(&t, NULL, stays, NULL) != 0) _exit(1);
        usleep(100000);
        syscall(SYS_exit, 0);
    }
    usleep(50000);
    CHECK(leftover_note("note", p) == 0);
    const unsigned long long start = leftover_start(p);
    usleep(150000);
    char exe[300];
    CHECK(start && leftover_start(p) == start && leftover_exe(p, exe, sizeof exe) != 0);
    CHECK(leftover_end("note", 50, 500, NULL) == LEFTOVER_KILLED && gone(p, SIGKILL) && leftover_start(p) == 0 && access("note", F_OK) != 0);
}

/* The caller is told to end while it waits: it does not wait on */
static void no_time_left(void) {
    const volatile int stop = 1;
    struct timespec a, b;
    const pid_t p = child(1, NULL);
    CHECK(leftover_note("note", p) == 0);
    clock_gettime(CLOCK_MONOTONIC, &a);
    CHECK(leftover_end("note", 5000, 5000, &stop) == LEFTOVER_KILLED && gone(p, SIGKILL));
    clock_gettime(CLOCK_MONOTONIC, &b);
    CHECK((b.tv_sec - a.tv_sec) * 1000 + (b.tv_nsec - a.tv_nsec) / 1000000 < 1000);
}

static void never_another(void) {
    char word[64], boot[64];
    CHECK(leftover_end("no-such-note", 10, 10, NULL) == LEFTOVER_NONE);
    const pid_t p = child(0, NULL);
    snprintf(word, sizeof word, " %llu\n", leftover_start(p));
    CHECK(leftover_note("note", p) == 0);
    change(word, " 12345\n");                   /* the number was given to another process since */
    CHECK(leftover_end("note", 50, 50, NULL) == LEFTOVER_NONE && lives(p) && access("note", F_OK) != 0);
    leftover_boot(boot, sizeof boot);
    CHECK(leftover_note("note", p) == 0);
    change(boot, "another-boot");
    CHECK(leftover_end("note", 50, 50, NULL) == LEFTOVER_NONE && lives(p));
    static const char *const bad[] = { "", "x\n", "\n\n\n", "boot\n-1 5\n/x\n", "boot\n1 5\n/x\n" };
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++) {
        FILE *f = fopen("note", "w");
        fputs(bad[i], f);
        fclose(f);
        CHECK(leftover_end("note", 10, 10, NULL) == LEFTOVER_NONE);
    }
    away(p);
    const pid_t other = child(0, "/bin/sleep");  /* another program, whatever the note says */
    CHECK(leftover_note("note", other) == 0 && leftover_end("note", 50, 50, NULL) == LEFTOVER_NONE && lives(other));
    away(other);
    const pid_t dead = child(0, NULL);
    CHECK(leftover_note("note", dead) == 0);
    kill(dead, SIGKILL);
    usleep(50000);                              /* nobody has waited for it yet */
    CHECK(leftover_end("note", 50, 50, NULL) == LEFTOVER_NONE && gone(dead, SIGKILL));
    CHECK(leftover_note("note", dead) == -1 && access("note", F_OK) != 0);
}

int main(void) {
    char dir[] = "/tmp/leftover-XXXXXX";
    if (!mkdtemp(dir) || chdir(dir) != 0) return 2;
    ends_ours();
    dead_but_for_a_thread();
    no_time_left();
    never_another();
    unlink("note");
    if (chdir("/") == 0) rmdir(dir);
    printf("leftover: %d checks, %d failed\n", g_checks, g_fails);
    return g_fails != 0;
}
