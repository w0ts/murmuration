/* Host driver for display.c's popup_remove and popup_ram_reclaim, which left_file.test.ts cuts out of it (PARTS). The app and
 * core.display are this program; who else has the page mapped, as home_over does, is a child that copies it row by row.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "tg_contract.h"
#include "tg_popup.h"
#undef TG_PATH_RAM_TMP
#define TG_PATH_RAM_TMP TMP

enum { W = 1920, H = 1080, ROUNDS = 200 };
#define LEN (sizeof(tg_popup_hdr) + (size_t)W * H * 4)
static const char RAM[] = TMP "/" TG_FILE_POPUP_FRAME;

/* what popup_remove uses besides, for a page that is not on the screen */
#define TG_LOG(h, level, ...) ((void)(h), fprintf(stderr, __VA_ARGS__))
typedef struct { int x0, y0, x1, y1; } XRect;
typedef struct { tg_popup_hdr *map; size_t len; int fd; dev_t dev; ino_t ino; const uint32_t *screen; } popmap;
static struct { void (*remove)(void *, void *); void (*invalidate)(void *, XRect); } E;
static void *H_;
#define H H_
static char g_pop_lock[256] = TMP "/popup.lock";
static popmap *g_still_pm, *g_pop_pm;
static void *g_pop_view, *g_pop_raw, *g_pop_group, *g_pop_parent;
static XRect g_pop_at;
static long g_slide_at;
static int g_cull, g_pop_empty;
static volatile uint32_t g_pop_have;
static void still_drop(void) {}
static void popup_ack(int shown) { (void)shown; }
static int out_begin(const popmap *pm) { return !pm; }
static void cull_reset(int *c, int w, int h) { *c = w + h; }
#include PARTS
#undef H

static int g_lock;
/* ui.c: the lock, then a new file, then the lock on it */
static int app_opens(int locks) {
    g_lock = open(g_pop_lock, O_RDWR | O_CREAT, 0600);
    assert(g_lock >= 0 && flock(g_lock, LOCK_EX | LOCK_NB) == 0);
    unlink(RAM);
    const int fd = open(RAM, O_RDWR | O_CREAT | O_EXCL, 0600);
    assert(fd >= 0 && (!locks || flock(fd, LOCK_SH) == 0) && ftruncate(fd, (off_t)LEN) == 0);
    return fd;
}
static void app_ends(int fd) { close(fd); close(g_lock); }
static popmap *core_maps(void) {
    popmap *pm = calloc(1, sizeof *pm);
    assert(pm);
    pm->fd = open(RAM, O_RDWR);
    pm->len = LEN;
    pm->map = mmap(NULL, LEN, PROT_READ, MAP_SHARED, pm->fd, 0);
    assert(pm->fd >= 0 && pm->map != MAP_FAILED);
    return pm;
}

/* Reads until it is told to end. *go: its end of that. As a program of its own it has none of our files: a lock would stay with it */
static pid_t reader(int *go) {
    int begun[2], ends[2];
    char c;
    assert(pipe(begun) == 0 && pipe(ends) == 0);
    const pid_t pid = fork();
    assert(pid >= 0);
    if (!pid) {
        for (int i = 3; i < 64; i++) if (i != begun[1] && i != ends[0]) close(i);
        const int fd = open(RAM, O_RDONLY);
        const uint8_t *m = mmap(NULL, LEN, PROT_READ, MAP_SHARED, fd, 0);
        if (m == MAP_FAILED || fcntl(ends[0], F_SETFL, O_NONBLOCK) || write(begun[1], "r", 1) != 1) _exit(1);
        while (read(ends[0], &c, 1) < 0) for (int y = 0; y < 1080; y++) {
            static volatile uint8_t row[W * 4];
            memcpy((void *)(uintptr_t)row, m + sizeof(tg_popup_hdr) + (size_t)y * sizeof row, sizeof row);
        }
        _exit(0);
    }
    close(begun[1]);
    close(ends[0]);
    assert(read(begun[0], &c, 1) == 1);
    close(begun[0]);
    *go = ends[1];
    return pid;
}
static int reads_on(pid_t pid, int go) {
    int st;
    usleep(3000);
    close(go);
    assert(waitpid(pid, &st, 0) == pid);
    return WIFEXITED(st) && WEXITSTATUS(st) == 0;
}
static int there(void) { return access(RAM, F_OK) == 0; }

int main(void) {
    int go, lost = 0;
    for (int n = 0; n < ROUNDS; n++) {
        const int fd = app_opens(1);
        popmap *pm = core_maps();
        const pid_t pid = reader(&go);
        usleep((useconds_t)(n * 37 % 2000));
        assert(unlink(RAM) == 0);
        app_ends(fd);
        popup_remove(pm);
        popup_ram_reclaim();
        lost += !reads_on(pid, go);
    }
    printf("closed %d times: %d readers lost\n", ROUNDS, lost);

    /* it crashed: the names stay */
    app_ends(app_opens(1));
    const int left = open(RAM, O_RDONLY);
    struct stat old, st;
    popmap *pm = core_maps();
    const pid_t pid = reader(&go);
    popup_remove(pm);
    popup_ram_reclaim();
    printf("left: %s, ", there() ? "there" : "gone");
    printf("still read %d, ", reads_on(pid, go));
    assert(fstat(left, &old) == 0);
    printf("free %d\n", old.st_nlink == 0);       /* with the last descriptor, which is this one */

    /* the next one begins: before it has locked its file, and after */
    const int fd = app_opens(0);
    popup_ram_reclaim();
    printf("new: there %d, ", there());
    assert(flock(fd, LOCK_SH) == 0);
    popup_ram_reclaim();
    assert(fstat(fd, &st) == 0);
    printf("there %d, another %d\n", there(), st.st_ino != old.st_ino);
    app_ends(fd);
    popup_ram_reclaim();
    close(left);

    /* without room in RAM its file has no lock: a page that core.display takes away goes on in the app */
    const int own = app_opens(0);
    popup_remove(core_maps());
    popup_ram_reclaim();
    assert(fstat(own, &st) == 0);
    printf("without a lock: whole %d\n", there() && st.st_size == (off_t)LEN);
    app_ends(own);
    return 0;
}
