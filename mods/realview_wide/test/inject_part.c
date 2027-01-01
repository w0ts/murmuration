/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* The library test/inject_test.c loads into its model process. */
#include <pthread.h>
#include <stdlib.h>
#include <unistd.h>

__attribute__((noreturn)) static void *stays(void *arg) { (void)arg; for (;;) pause(); }

__attribute__((noreturn)) static void *ends(void *arg) { (void)arg; usleep(200000); _exit(3); }

int part_arm(const char *arg) {
    pthread_t t;
    free(malloc(100000));
    if (pthread_create(&t, NULL, arg[0] == 'x' ? ends : stays, NULL)) return -1;
    usleep(arg[0] == 's' || arg[0] == 'x' ? 1500000 : 20000);     /* 's': slowly, 'x': the process ends meanwhile */
    return arg[0] == 'n' ? 7 : 0;
}
