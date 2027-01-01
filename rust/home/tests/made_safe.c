/* made_safe.c: put before the C library by made_safe.rs. What is made safe on the card or gets its name is a line in $MADE_SAFE, in order.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void say(const char *what, const char *path) {
    const char *name = strrchr(path, '/'), *to = getenv("MADE_SAFE");
    FILE *f = to ? fopen(to, "a") : NULL;
    if (!f) abort();
    fprintf(f, "%s %s\n", what, name ? name + 1 : path);
    fclose(f);
}

int fsync(int fd) {
    char link[40], path[500];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    const ssize_t n = readlink(link, path, sizeof path - 1);
    if (n < 0) abort();
    path[n] = 0;
    say("safe", path);
    return ((int (*)(int))dlsym(RTLD_NEXT, "fsync"))(fd);
}

int rename(const char *from, const char *to) {
    say("name", to);
    return ((int (*)(const char *, const char *))dlsym(RTLD_NEXT, "rename"))(from, to);
}
