// SPDX-License-Identifier: AGPL-3.0-or-later
/* The adjuster's file (../adjust.c) when it cannot be read, is damaged, when the storage is full, and with another writer beside it.
 *     adjust_save_test <an empty folder>, which is $TG_ROOT, too */
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#include <errno.h>

static long g_room = -1;                /* bytes that still fit on the storage */
static ssize_t some_write(int fd, const void *p, size_t n)
{
    if (g_room < 0) return write(fd, p, n);
    if (!g_room) { errno = ENOSPC; return -1; }
    if ((long)n > g_room) n = (size_t)g_room;
    const ssize_t w = write(fd, p, n);
    if (w > 0) g_room -= w;
    return w;
}
static long g_good = -1;                /* bytes of a file that can be read */
static ssize_t some_read(int fd, void *p, size_t n)
{
    const off_t at = g_good < 0 ? -1 : lseek(fd, 0, SEEK_CUR);
    if (at < 0) return read(fd, p, n);
    if (at >= g_good) { errno = EIO; return -1; }
    return read(fd, p, (long)n > g_good - at ? (size_t)(g_good - at) : n);
}
#define write some_write
#define read some_read
#include "../../tinkerglass/device/runtime/common/tgc.c"
#include "../adjust.c"
#undef write
#undef read

static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

static char g_copy[TGC_PATH_MAX + 16];
static void put(const char *path, const char *text, size_t n)
{
    FILE *f = fopen(path, "w");
    if (!f || fwrite(text, 1, n, f) != n || fclose(f)) { perror(path); exit(2); }
}
static int is(const char *path, const char *text, size_t n)
{
    static char t[8192];
    FILE *f = fopen(path, "r");
    if (!f) return 0;
    const size_t got = fread(t, 1, sizeof t, f);
    fclose(f);
    return got == n && !memcmp(t, text, n);
}
#define IS(path, text) is(path, text, strlen(text))
#define WHOLE "camera=2\n1=4 0 0\n2=1 1 1\n3=2 2 2\n4=0 0 0\n"

/* As the page does it: a key, and the save that follows. What save_end() says */
static int key(int tile, int dir) { adjust_step(&g_set, tile, dir); g_unsaved = 1; save_begin(); return save_end(1); }
static void fresh(const char *text, size_t n) { unlink(g_copy); chmod(g_path, 0644); put(g_path, text, n); g_unsaved = 0; page_load(); }

int main(int argc, char **argv)
{
    if (argc != 2) return 2;
    char dir[TGC_PATH_MAX], run[TGC_PATH_MAX];
    tgc_mkdirs(tgc_path(dir, sizeof dir, TG_PATH_ANALOG_DIR), 0755);
    tgc_mkdirs(tgc_join(run, sizeof run, TG_PATH_RUN, "analog"), 0755);
    tgc_join(g_path, sizeof g_path, dir, TONE_FILE);
    snprintf(g_copy, sizeof g_copy, "%s.broken", g_path);

    /* none yet, and a whole one */
    page_load();
    CHECK(!g_unread && key(AD_BRIGHT, 1) == 1 && IS(g_path, "camera=1\n1=1 0 0\n2=0 0 0\n3=0 0 0\n4=0 0 0\n"));
    fresh(WHOLE, strlen(WHOLE));
    CHECK(key(AD_BRIGHT, 1) == 1 && IS(g_path, "camera=2\n1=4 0 0\n2=2 1 1\n3=2 2 2\n4=0 0 0\n") && access(g_copy, F_OK));

    /* not to be read when the page opens: nothing is written, and what is in it counts as soon as it can be */
    fresh(WHOLE, strlen(WHOLE));
    chmod(g_path, 0);
    page_load();
    CHECK(g_unread && g_set.camera == 0);
    adjust_step(&g_set, AD_BRIGHT, 1);
    g_unsaved = 1;
    chmod(g_path, 0644);
    adjust_finish();
    CHECK(IS(g_path, WHOLE));
    load_begin();
    CHECK(save_end(1) == 1 && !g_unread && g_set.camera == 1 && g_set.set[1].bright == 1 && IS(g_path, WHOLE));

    /* it could be when the page opened, and cannot now: not written over, and later the change goes in */
    chmod(g_path, 0);
    CHECK(key(AD_COLOUR, 1) == -1 && g_unsaved && !g_unread && strstr(g_why, "not readable"));
    chmod(g_path, 0644);
    CHECK(IS(g_path, WHOLE));
    save_begin();
    CHECK(save_end(1) == 1 && IS(g_path, "camera=2\n1=4 0 0\n2=1 1 2\n3=2 2 2\n4=0 0 0\n"));

    /* the storage fails in its middle */
    fresh(WHOLE, strlen(WHOLE));
    g_good = 17;
    CHECK(key(AD_BRIGHT, 1) == -1 && IS(g_path, WHOLE) && access(g_copy, F_OK));
    page_load();
    CHECK(g_unread);
    g_good = -1;

    /* damaged: a copy first, and what can be read of it counts */
    static char zeros[200], many[4096];
    fresh(zeros, sizeof zeros);
    CHECK(!g_unread && key(AD_BRIGHT, 1) == 1 && is(g_copy, zeros, sizeof zeros) && IS(g_path, "camera=1\n1=1 0 0\n2=0 0 0\n3=0 0 0\n4=0 0 0\n"));
    static const char CUT[] = "camera=2\n1=4 0 0\n2=1 1 1\n3=2 2";
    fresh(CUT, sizeof CUT - 1);
    CHECK(key(AD_BRIGHT, 1) == 1 && IS(g_copy, CUT) && IS(g_path, "camera=2\n1=4 0 0\n2=2 1 1\n3=0 0 0\n4=0 0 0\n"));
    static const char HOLE[] = "camera=2\n\0\0\0\n2=1 1 1\n";
    fresh(HOLE, sizeof HOLE - 1);
    CHECK(key(AD_BRIGHT, 1) == 1 && is(g_copy, HOLE, sizeof HOLE - 1) && IS(g_path, "camera=2\n1=0 0 0\n2=2 1 1\n3=0 0 0\n4=0 0 0\n"));
    snprintf(many, sizeof many, "camera=2\n2=1 1 1\n");
    for (size_t n = strlen(many); n + 5 < 2000; n += 4) strcpy(many + n, "x=y\n");
    fresh(many, strlen(many));
    CHECK(key(AD_BRIGHT, 1) == 1 && IS(g_copy, many) && IS(g_path, "camera=2\n1=0 0 0\n2=2 1 1\n3=0 0 0\n4=0 0 0\n"));
    /* the next damaged one leaves the copy of before alone */
    put(g_path, zeros, sizeof zeros);
    char second[TGC_PATH_MAX + 16];
    snprintf(second, sizeof second, "%s.broken2", g_path);
    CHECK(key(AD_BRIGHT, 1) == 1 && IS(g_copy, many) && is(second, zeros, sizeof zeros));
    unlink(second);

    /* full: as it was, no half copy */
    char half[TGC_PATH_MAX + 32];
    snprintf(half, sizeof half, "%s.copy.%d", g_path, (int)getpid());
    for (int room = 0; room < 250; room += 7) {
        fresh(room & 1 ? zeros : WHOLE, room & 1 ? sizeof zeros : strlen(WHOLE));
        g_room = room;
        const int r = key(AD_BRIGHT, 1);
        g_room = -1;
        if (r == 1) continue;
        CHECK(g_unsaved && (room & 1 ? is(g_path, zeros, sizeof zeros) : IS(g_path, WHOLE)));
        CHECK(access(g_copy, F_OK) || is(g_copy, zeros, sizeof zeros));
        CHECK(access(half, F_OK));
        save_begin();
        CHECK(save_end(1) == 1);                                /* room again */
    }

    /* somebody else has changed another camera and the one in use since the page opened, and a key came while it was written */
    fresh(WHOLE, strlen(WHOLE));
    put(g_path, "camera=2\n1=4 0 0\n2=1 1 1\n3=9 9 9\n4=0 0 7\n", 41);
    adjust_step(&g_set, AD_CONTRAST, 1);
    save_begin();
    adjust_step(&g_set, AD_BRIGHT, -1);
    CHECK(save_end(1) == 1 && IS(g_path, "camera=2\n1=4 0 0\n2=1 2 1\n3=9 9 9\n4=0 0 7\n"));
    CHECK(g_set.set[1].bright == 0 && g_set.set[1].contrast == 2 && g_set.set[2].bright == 9);
    g_unsaved = 1;
    save_begin();
    CHECK(save_end(1) == 1 && IS(g_path, "camera=2\n1=4 0 0\n2=0 2 1\n3=9 9 9\n4=0 0 7\n"));

    /* two of them at once, each on its own camera */
    fresh("camera=1\n1=-10 0 0\n2=-10 0 0\n3=0 0 0\n4=0 0 0\n", 44);
    const pid_t other = fork();
    for (int i = 0; i < 20; i++) {
        adjust_value(&g_set, AD_BRIGHT);
        g_set.set[other ? 0 : 1].bright++;
        g_unsaved = 1;
        save_begin();
        if (save_end(1) != 1) fails++;
    }
    if (!other) _exit(fails != 0);
    int st;
    waitpid(other, &st, 0);
    CHECK(st == 0 && IS(g_path, "camera=1\n1=10 0 0\n2=10 0 0\n3=0 0 0\n4=0 0 0\n"));

    /* the lock is somebody's for long: it says so after half a second, and the page goes on meanwhile */
    char lock[TGC_PATH_MAX];
    tgc_join(lock, sizeof lock, run, "picture.lock");
    const int fd = open(lock, O_RDWR | O_CLOEXEC);
    CHECK(fd >= 0 && flock(fd, LOCK_EX) == 0);
    g_set.set[0].bright = 0;
    const int64_t at = tgc_mono_ms();
    save_begin();
    CHECK(tgc_mono_ms() - at < 100 && !save_end(0));
    CHECK(save_end(1) == -1 && tgc_mono_ms() - at < 2000 && g_unsaved);
    close(fd);
    printf(fails ? "%d failed\n" : "ok\n", fails);
    return fails != 0;
}
