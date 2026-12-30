/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * picture_places.h: where in memory this receiver has the pictures that it shows, in run/radio/places-<pid>. The same file in each of
 * our receivers. A name of its own for each process: a player that runs while the receiver has lent the screen has its own note.
 * Who shares the picture takes what lies in these places and nothing else: menus, a login or
 * DJI's screen are never in them.
 *
 *   boot=<boot id>  pid=<n>  start=<field 22 of /proc/<pid>/stat>  format=nv12     a line each, then for each picture
 *   at=<physical address, hex> size=<bytes>                                        and last
 *   end=<number of pictures>
 *
 * Written once the memory is there, and again when there is more of it. Taken away BEFORE any of it is given back. Who only lends
 * the plane keeps its memory, and so the note: the display says whose the picture is then. After a crash it
 * stays, but then no program with this pid and start has the layer. The next receiver takes it away.
 *
 * The picture never depends on it: nothing here waits for anybody, and whatever fails, there is no note and the receiver goes on.
 * From one thread at a time, and not from a signal handler.
 */
#ifndef PICTURE_PLACES_H
#define PICTURE_PLACES_H

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

#include "tg_contract.h"

#define PLACES_MOST 32
#ifndef PLACES_BOOT_ID
#define PLACES_BOOT_ID "/proc/sys/kernel/random/boot_id"
#endif
#ifndef PLACES_STAT
#define PLACES_STAT "/proc/self/stat"
#endif

/* duss_hal_mem_get_phys_addr and duss_hal_mem_get_size of libduml_hal.so: both only read what the library noted when it got the memory.
 * The first is also what the library itself tells the display with each picture. NULL: this library has none */
typedef int (*places_at_fn)(void *mem, uint64_t *at);
typedef int (*places_size_fn)(void *mem, uint32_t *size);

/* The first `cap` - 1 bytes of a small file as text. 0, or -1 */
static inline int places_read(const char *path, char *out, size_t cap) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t n = read(fd, out, cap - 1);
    close(fd);
    out[n > 0 ? n : 0] = 0;
    return n > 0 ? 0 : -1;
}

/* When this process began, in the kernel's ticks. The program's name, field 2, may have blanks and brackets in it. 0: not known */
static inline unsigned long long places_start(void) {
    char text[512];
    if (places_read(PLACES_STAT, text, sizeof text) != 0) return 0;
    const char *p = strrchr(text, ')');
    for (int field = 2; p && field < 22; field++) p = strchr(p + 1, ' ');
    return p ? strtoull(p, NULL, 10) : 0;
}

static inline int places_path(char *out, size_t cap) {
    const char *root = getenv("TG_RUN_ROOT");
    const int n = snprintf(out, cap, "%s/radio/places-%d", root && *root ? root : TG_PATH_RUN, (int)getpid());
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

/* Before memory is given back, and at the end */
static inline void places_withdraw(void) {
    char path[256];
    if (places_path(path, sizeof path) != 0 || unlink(path) == 0 || errno == ENOENT) return;
    const int fd = open(path, O_WRONLY | O_TRUNC | O_CLOEXEC);  /* an empty one says as little */
    if (fd >= 0) close(fd);
}

/* The notes of receivers that were killed. Once in a process, with its first note: a later one may be written while it flies.
 * Only files of exactly such a name, and none whose process may live */
static inline void places_sweep(void) {
    static int is_done;
    char path[256];
    if (is_done || places_path(path, sizeof path) != 0) return;
    is_done = 1;
    *strrchr(path, '/') = 0;
    DIR *const all = opendir(path);
    if (!all) return;
    for (struct dirent *e; (e = readdir(all)) != NULL;) {
        if (strncmp(e->d_name, "places-", 7) != 0 || e->d_name[7] < '1' || e->d_name[7] > '9') continue;
        char *end;
        errno = 0;
        const long pid = strtol(e->d_name + 7, &end, 10);
        if (errno || pid > INT_MAX || (*end && strcmp(end, ".new") != 0)) continue;
        if (kill((pid_t)pid, 0) != 0 && errno == ESRCH) unlinkat(dirfd(all), e->d_name, 0);
    }
    closedir(all);
}

/* The note's text. Its length, or -1: something is not known */
static inline int places_text(char *out, size_t cap, places_at_fn at_of, places_size_fn size_of, void *const *mem, int count) {
    char boot[64];
    const unsigned long long start = places_start();
    if (!at_of || !size_of || count < 1 || count > PLACES_MOST || !start || places_read(PLACES_BOOT_ID, boot, sizeof boot) != 0) return -1;
    boot[strcspn(boot, "\n")] = 0;
    int n = snprintf(out, cap, "boot=%s\npid=%d\nstart=%llu\nformat=nv12\n", boot, (int)getpid(), start);
    for (int i = 0; i < count && n > 0 && (size_t)n < cap; i++) {
        uint64_t at = 0;
        uint32_t size = 0;
        if (!mem[i] || at_of(mem[i], &at) != 0 || size_of(mem[i], &size) != 0 || !at || !size) return -1;
        n += snprintf(out + n, cap - (size_t)n, "at=0x%llx size=%u\n", (unsigned long long)at, size);
    }
    if (n > 0 && (size_t)n < cap) n += snprintf(out + n, cap - (size_t)n, "end=%d\n", count);
    return n > 0 && (size_t)n < cap ? n : -1;
}

/* All pictures that this process may show from now on, by their memory. Whole or not at all. 0, or -1: there is no note */
static inline int places_note(places_at_fn at_of, places_size_fn size_of, void *const *mem, int count) {
    char path[256], new_one[264], text[1536];
    if (places_path(path, sizeof path) != 0) return -1;
    places_sweep();
    snprintf(new_one, sizeof new_one, "%s.new", path);
    const int n = places_text(text, sizeof text, at_of, size_of, mem, count);
    const int fd = n > 0 ? open(new_one, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644) : -1;
    int is_whole = fd >= 0 && write(fd, text, (size_t)n) == n;
    if (fd >= 0) is_whole = close(fd) == 0 && is_whole;
    unlink(path);                                               /* over an old one, a rename may wait for the disk. None for a moment: no video */
    if (is_whole && rename(new_one, path) == 0) return 0;
    if (fd >= 0) unlink(new_one);
    places_withdraw();                                          /* an older one may not have all of them */
    fprintf(stderr, "picture places: no note: this picture cannot be shared\n");
    return -1;
}

#endif
