/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* tgc_cfg_set as the goggles' programs call it, below $TG_ROOT:
 *   cfg_set set <mod> <key> <value>     "0", or "-1 <errno's name for us> <words>"
 *   cfg_set get <mod> <keys, with commas> x    their values, one line each: "<key>=<value>"
 *   cfg_set clear x x x                 tgc_cfg_clear_left()
 *   cfg_set many <mod> <key> <times>    that key from 1 up to `times`, one write each; a failed one ends it
 * $FULL_AFTER: so many bytes still fit on the storage; $BAD_AFTER: so many of a .conf can be read, then the storage fails. */
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static long g_room = -1;
static ssize_t some_write(int fd, const void *p, size_t n) {
    if (g_room < 0) return write(fd, p, n);
    if (!g_room) { errno = ENOSPC; return -1; }
    if ((long)n > g_room) n = (size_t)g_room;
    const ssize_t w = write(fd, p, n);
    if (w > 0) g_room -= w;
    return w;
}
static long g_good = -1;
static ssize_t some_read(int fd, void *p, size_t n) {
    char link[64], name[512];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    const ssize_t len = g_good < 0 ? 0 : readlink(link, name, sizeof name);
    const off_t at = len > 5 && !memcmp(name + len - 5, ".conf", 5) ? lseek(fd, 0, SEEK_CUR) : -1;
    if (at < 0) return read(fd, p, n);
    if (at >= g_good) { errno = EIO; return -1; }
    return read(fd, p, (long)n > g_good - at ? (size_t)(g_good - at) : n);
}
#define write some_write
#define read some_read
#include "../tgc.c"
#undef write
#undef read

int main(int argc, char **argv) {
    if (argc != 5) return 2;
    const char *key = argv[3], *room = getenv("FULL_AFTER"), *good = getenv("BAD_AFTER");
    char bad[TGC_CFG_KEY], n[16];
    if (good) g_good = atol(good);
    if (!strcmp(argv[1], "clear")) { tgc_cfg_clear_left(); return 0; }
    if (!strcmp(argv[1], "get")) {
        for (char *k = strtok(argv[3], ","); k; k = strtok(NULL, ",")) {
            char v[TGC_CFG_VALUE];
            printf("%s=%s\n", k, tgc_cfg_get(argv[2], k, v, sizeof v) < 0 ? "?" : v);
        }
        return 0;
    }
    if (room) g_room = atol(room);
    const int many = !strcmp(argv[1], "many"), times = many ? atoi(argv[4]) : 1;
    for (int i = 1; i <= times; i++) {
        const char *value = many ? n : argv[4];
        snprintf(n, sizeof n, "%d", i);
        if (tgc_cfg_set(argv[2], 1, &key, &value, NULL, bad, sizeof bad) == 0) continue;
        const int e = errno;
        printf("-1 %s %s\n", e == EACCES ? "EACCES" : e == EISDIR ? "EISDIR" : e == ENOSPC ? "ENOSPC" : e == EEXIST ? "EEXIST" : e == EIO ? "EIO" : e == EILSEQ ? "EILSEQ" : e == ETIMEDOUT ? "ETIMEDOUT" : "other", strerror(e));
        return 0;
    }
    puts("0");
    return 0;
}
