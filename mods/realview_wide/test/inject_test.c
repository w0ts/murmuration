/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* inject.c on a model of DJI's media server, on real Linux for aarch64 (test/inject_vm.sh). A thread waits in epoll_wait() as the
 * encoder does and counts how often it is interrupted, two more load libraries and take memory; the main thread naps in a loop as
 * DJI's does, in functions of the same shape as Android's.   inject_test <folder of inject_part.so> */
#define _GNU_SOURCE
#include <assert.h>
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "../inject.h"

/* Android's nanosleep() and usleep() (its frame, too), and a loop that calls it. model_loop(count, results): what every nap returned */
__asm__(".text\n"
        "model_nanosleep: mov x8, #101\n svc #0\n ret\n"
        ".global model_usleep\nmodel_usleep: sub sp, sp, #0x40\n stp x29, x30, [sp, #0x30]\n add x29, sp, #0x30\n"
        "stp xzr, x0, [sp, #8]\n add x0, sp, #8\n mov x1, xzr\n bl model_nanosleep\n"
        "ldp x29, x30, [sp, #0x30]\n add sp, sp, #0x40\n ret\n"
        ".global model_nap\nmodel_nap: stp x29, x30, [sp, #-16]!\n mov x29, sp\n bl model_usleep\n"
        ".global model_back\nmodel_back: ldp x29, x30, [sp], #16\n ret\n");
long model_usleep(long ns), model_nap(long ns);
extern char model_back[], __executable_start[];

struct seen { atomic_int eintr, waits, naps, bad_naps, short_naps, usr1, elsewhere, rc; } *S;

__attribute__((noreturn)) static void *encoder(void *arg) {
    int e = epoll_create1(0);
    struct epoll_event ev;
    (void)arg;
    for (;;) {
        if (epoll_wait(e, &ev, 1, 30) < 0 && errno == EINTR) atomic_fetch_add(&S->eintr, 1);
        atomic_fetch_add(&S->waits, 1);
    }
}
__attribute__((noreturn, unused)) static void *busy(void *arg) {
    for (;;) {
        void *h = dlopen(arg, RTLD_NOW);
        free(malloc(3000));
        if (h) dlclose(h);
        usleep(500);
    }
}
static void on_usr1(int s) { (void)s; atomic_fetch_add(&S->usr1, 1); }
static long long now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000000ll + t.tv_nsec; }

static void model(void) {
    pthread_t t;
    signal(SIGUSR1, on_usr1);
    pthread_create(&t, NULL, encoder, NULL);
#ifndef BEFORE                          /* it hangs then, with every thread stopped: one of them has the loader's lock */
    pthread_create(&t, NULL, busy, "libm.so.6");
    pthread_create(&t, NULL, busy, "libm.so.6");
#endif
    for (;;) {
        const long long from = now();
        const int usr1 = S->usr1;
        const long r = atomic_load(&S->elsewhere) ? model_usleep(50000000) : model_nap(50000000);
        if (usr1 == S->usr1 && r != 0) atomic_fetch_add(&S->bad_naps, 1);
        if (usr1 == S->usr1 && now() - from < 50000000) atomic_fetch_add(&S->short_naps, 1);
        atomic_fetch_add(&S->naps, 1);
    }
}

static pid_t start(void) {
    memset(S, 0, sizeof *S);
    pid_t p = fork();
    if (!p) { model(); _exit(1); }
    usleep(300000);
    return p;
}
static void end(pid_t p) { int st; kill(p, SIGKILL); waitpid(p, &st, 0); }
/* It still lives, naps, and is traced by nobody */
static bool well(pid_t p) {
    char path[64], line[200];
    const int naps = S->naps, waits = S->waits;
    int tracer = -1;
    usleep(500000);
    snprintf(path, sizeof path, "/proc/%d/status", p);
    FILE *f = fopen(path, "r");
    while (f && fgets(line, sizeof line, f)) sscanf(line, "TracerPid: %d", &tracer);
    if (f) fclose(f);
    int st = 0;
    const bool gone = waitpid(p, &st, WNOHANG) == p;
    const bool yes = !gone && tracer == 0 && S->naps > naps + 2 && S->waits > waits + 2;
    if (!yes) printf("not well: gone %d (%x), tracer %d, naps %d to %d, waits %d to %d\n", gone, st, tracer, naps, S->naps, waits, S->waits);
    return yes;
}

static volatile sig_atomic_t cancel;
static char part[300], self[300], err[200];
static int load(pid_t p, const char *arg, long *r) {
#ifdef BEFORE
    return inject_call(p, part, "part_arm", arg, 1000, r, err, sizeof err);
#else
    const struct inject_rest rest = {self, (uint64_t)(model_back - __executable_start)};
    return inject_call(p, &rest, part, "part_arm", arg, 1000, r, err, sizeof err);
#endif
}

int main(int argc, char **argv) {
    assert(argc == 2);
    setvbuf(stdout, NULL, _IONBF, 0);
    snprintf(part, sizeof part, "%s/inject_part.so", argv[1]);
    self[readlink("/proc/self/exe", self, sizeof self - 1)] = 0;
    S = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    long r = -1;

    /* twenty loadings: no other thread notices, no nap comes back early or with an error */
    pid_t p = start();
    for (int i = 0; i < 20; i++) {
        int rc = load(p, i & 1 ? "n" : "0", &r);
        if (rc || r != (i & 1 ? 7 : 0)) { printf("loading %d: %d, %ld, %s\n", i, rc, r, err); return 1; }
    }
    const bool fine = well(p);
    printf("20 loadings: %d interrupted waits of %d, %d bad naps, %d short, well %d\n", S->eintr, S->waits, S->bad_naps, S->short_naps, fine);
    assert(fine && S->eintr == 0 && S->bad_naps == 0 && S->short_naps == 0);
#ifndef BEFORE
    /* signals that come during a call are not lost */
    pid_t sender = fork();
    if (!sender) { usleep(500000); kill(p, SIGUSR1); _exit(0); }
    assert(load(p, "s", &r) == 0 && r == 0);
    waitpid(sender, NULL, 0);
    assert(well(p) && S->usr1 == 1 && S->eintr <= 1);

    /* asleep, but called from elsewhere: let go every time, nothing loaded */
    atomic_store(&S->elsewhere, 1);
    usleep(200000);
    const int before = S->eintr;
    int rc = load(p, "0", &r);
    printf("elsewhere: %d, %s\n", rc, err);
    assert(rc == -3 && well(p) && S->eintr == before && S->bad_naps == 0 && S->short_naps == 0);
    end(p);

    /* cancelled in the middle of a call: said to be in an unknown state, and not left stopped */
    p = start();
    inject_set_cancel(&cancel);
    pid_t me = getpid();
    signal(SIGALRM, SIG_DFL);
    void on_alarm(int s) { (void)s; cancel = 1; }
    signal(SIGALRM, on_alarm);
    alarm(1);
    rc = load(p, "s", &r);
    if (rc == 0) { cancel = 0; alarm(1); rc = load(p, "s", &r); }
    printf("cancelled: %d, %s\n", rc, err);
    assert(getpid() == me && rc == -2 && well(p));
    cancel = 0;
    inject_set_cancel(NULL);
    end(p);

    /* the model ends by itself in our call, or is killed at any moment: gone, not "in an unknown state", and its parent hears of it
     * while the loader still lives. The loader is a process of its own, as init's service is not our child, either */
    int gone = 0;
    for (int i = 0; i < 40; i++) {
        p = start();
        atomic_store(&S->rc, 1);
        pid_t loader = fork();
        if (!loader) {
            int k = 0;
            while (k == 0) k = load(p, i ? "0" : "x", &r);
            atomic_store(&S->rc, k);
            for (;;) pause();
        }
        if (i) {
            usleep(3000 + i * 1300);
            kill(p, SIGKILL);
        }
        int st = 0, heard = 0;
        for (int k = 0; k < 200 && !(heard && S->rc != 1); k++) {
            usleep(50000);
            if (!heard) heard = waitpid(p, &st, WNOHANG) == p;
        }
        if (!heard || S->rc != -1) printf("model ended, round %d: parent heard %d, loader said %d\n", i, heard, S->rc);
        assert(heard && (S->rc == -1 || (i && S->rc == -3)));
        gone += S->rc == -1;
        end(loader);
    }
    printf("model ended 40 times: %d while loading, none unknown\n", gone);

    /* the loader is killed at any moment: outside a call the model lives on; in one it ends, but is never left stopped */
    int lived = 0, ended = 0;
    for (int i = 0; i < 40; i++) {
        p = start();
        pid_t loader = fork();
        if (!loader) { for (;;) load(p, "0", &r); }
        usleep(3000 + i * 2700);
        end(loader);
        int st;
        siginfo_t end_of = {0};
        const int naps = S->naps;                       /* a call may still run, and then return to nowhere: wait for either */
        for (int k = 0; k < 200 && S->naps < naps + 2 && !end_of.si_pid; k++) {
            usleep(100000);
            waitid(P_PID, (id_t)p, &end_of, WEXITED | WNOHANG | WNOWAIT);
        }
        if (waitpid(p, &st, WNOHANG) == p) { ended++; assert(WIFSIGNALED(st) && WTERMSIG(st) == SIGSEGV); continue; }
        const bool on = well(p);
        if (!on || S->eintr) printf("killed after %d us: %d interrupted\n", 3000 + i * 2700, S->eintr);
        assert(on && S->eintr == 0);
        lived++;
        end(p);
    }
    printf("loader killed 40 times: model lived %d, ended %d, never left stopped\n", lived, ended);
#else
    end(p);
#endif
    puts("inject_test: ok");
    return 0;
}
