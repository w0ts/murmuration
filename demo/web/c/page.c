/* What the goggles do around Home, for a browser: core.display, which lays Home's popup and the strip over the
 * picture. Everything runs on one thread, so nothing here waits.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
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
#include <sys/statvfs.h>
#include <unistd.h>

#include <emscripten/emscripten.h>

#include "behind.h"
#include "scene.h"
#include "tgc.h"
#include "ui_internal.h"

#define SHOWN __attribute__((used, visibility("default")))
enum { W = TG_UI_W, H = TG_UI_H };

/* ---- buttons -------------------------------------------------------------- */

/* There are none: all presses come from the web page (rust/app/src/remote.rs) */
int tg_ui_key(tg_ui *ui, int timeout_ms) { (void)timeout_ms; return ui->canvas ? TG_UI_EXIT : TG_UI_NONE; }
int tg_ui_held(tg_ui *ui) { (void)ui; return 0; }

/* ---- the frames of Home and of the strip ---------------------------------- */

/* A file in memory that two programs share is not shared here: the frames are taken where they are written */
enum { MAPS = 8 };
static struct { tg_popup_hdr *at; size_t len; } g_map[MAPS];

void *__real_mmap(void *at, size_t len, int prot, int flags, int fd, off_t off);
int __real_munmap(void *at, size_t len);
void *__wrap_mmap(void *at, size_t len, int prot, int flags, int fd, off_t off);
int __wrap_munmap(void *at, size_t len);

void *__wrap_mmap(void *at, size_t len, int prot, int flags, int fd, off_t off) {
    if (!(flags & MAP_SHARED) || fd < 0 || len < sizeof(tg_popup_hdr)) return __real_mmap(at, len, prot, flags, fd, off);
    for (int i = 0; i < MAPS; i++)
        if (!g_map[i].at) {
            g_map[i].at = calloc(1, len);
            g_map[i].len = len;
            return g_map[i].at ? (void *)g_map[i].at : MAP_FAILED;
        }
    errno = ENOMEM;
    return MAP_FAILED;
}

int __wrap_munmap(void *at, size_t len) {
    for (int i = 0; i < MAPS; i++)
        if (at && g_map[i].at == at) {
            free(at);
            g_map[i].at = NULL;
            return 0;
        }
    return __real_munmap(at, len);
}

/* tg_popup_hdr with a whole frame in it. `popup`: Home's own has a sign of life behind the pixels, the strip has not */
static const tg_popup_hdr *frame(int popup) {
    for (int i = 0; i < MAPS; i++) {
        const tg_popup_hdr *h = g_map[i].at;
        if (!h || h->magic != TG_POPUP_MAGIC || h->seq < 2) continue;
        const size_t pixels = sizeof *h + (size_t)h->w * (size_t)h->h * 4;
        if ((g_map[i].len > pixels) == popup) return h;
    }
    return NULL;
}

/* ---- the picture under them ----------------------------------------------- */

enum { GROUND_DARK, GROUND_TEST, GROUND_NOISE, GROUND_FILM, GROUND_ROOM };
static int g_ground, g_still;
static double g_touched;
static struct { int look, ms; } g_film;
static uint32_t g_ground_px[W * H], g_out[W * H];

SHOWN void page_ground(int which) { g_ground = which; }
/* Where the recording is */
SHOWN void page_film(int look, int ms) { g_film.look = look; g_film.ms = ms; }
/* Who looks wants nothing to move by itself */
SHOWN void page_still(int is) { g_still = is; }
/* Somebody has clicked, tapped or pressed a key */
SHOWN void page_touched(void) { g_touched = emscripten_get_now(); }

static uint32_t g_random = 2463534242u;
static uint32_t random_next(void) {
    g_random ^= g_random << 13;
    g_random ^= g_random >> 17;
    return g_random ^= g_random << 5;
}

static void box(int x, int y, int w, int h, uint32_t c) {
    for (int j = y < 0 ? 0 : y; j < y + h && j < H; j++)
        for (int i = x < 0 ? 0 : x; i < x + w && i < W; i++) g_ground_px[j * W + i] = c;
}

/* Colour bars, steps of grey, and a line that moves: computed, nobody's picture */
static void test_picture(int64_t ms) {
    static const uint32_t bars[8] = { 0xbfbfbf, 0xbfbf00, 0x00bfbf, 0x00bf00, 0xbf00bf, 0xbf0000, 0x0000bf, 0x101010 };
    for (int i = 0; i < 8; i++) {
        box(i * W / 8, 0, W / 8, H * 2 / 3, bars[i]);
        const uint32_t grey = (uint32_t)i * 255 / 7;
        box(i * W / 8, H * 2 / 3, W / 8, H / 3, grey << 16 | grey << 8 | grey);
    }
    const int x = (int)(ms / 4 % W);
    box(x, H * 2 / 3, 12, H / 3, 0xe0503c);
}

static void noise(void) {
    for (int y = 0; y < H; y += 4)
        for (int x = 0; x < W; x += 4) {
            const uint32_t v = 24 + (random_next() >> 24) / 3, c = v << 16 | v << 8 | v;
            for (int j = 0; j < 4; j++) for (int i = 0; i < 4; i++) g_ground_px[(y + j) * W + x + i] = c;
        }
}

/* ---- a landscape: a recording, or the room in front of the goggles (scene.h) ---- */

enum { SW = W / 2, SH = H / 2, CELL = SW / BH_SW };
static uint32_t g_scene[SW * SH];

static uint32_t half(uint32_t a, uint32_t b) { return (a & b) + ((a ^ b) >> 1 & 0x7f7f7f); }

/* g_scene twice as large, between its pixels */
static void enlarge(void) {
    static uint32_t line[2][W];
    for (int y = 0; y < SH; y++) {
        uint32_t *one = line[y & 1], *before = line[~y & 1];
        const uint32_t *from = g_scene + (size_t)y * SW;
        for (int x = 0; x < SW - 1; x++) { one[2 * x] = from[x]; one[2 * x + 1] = half(from[x], from[x + 1]); }
        one[W - 2] = one[W - 1] = from[SW - 1];
        uint32_t *to = g_ground_px + (size_t)(2 * y) * W;
        memcpy(to, one, sizeof line[0]);
        if (y) for (int x = 0; x < W; x++) to[x - W] = half(before[x], one[x]);
        if (y == SH - 1) memcpy(to + W, one, sizeof line[0]);
    }
}

static bh_t g_behind;

/* A small file of Home's, whole. 0: there is none */
static int text_of(const char *name, char *out, size_t n) {
    char path[TGC_PATH_MAX];
    const char *root = getenv("HOME_ROOT");
    snprintf(path, sizeof path, "%s/run/display/%s", root ? root : "", name);
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    const ssize_t got = fd < 0 ? 0 : read(fd, out, n - 1);
    if (fd >= 0) close(fd);
    out[got > 0 ? got : 0] = 0;
    return got > 0;
}

/* The tiny soft picture that DJI's video service gives home_over: here from g_scene. px: how far it is spread, one standard deviation */
static void soften(bh_small *s, int px, int64_t now) {
    static float cell[3][BH_SH][BH_SW], across[3][BH_SH][BH_SW];
    enum { REACH = 5 };
    float part[REACH + 1], all = 0;
    /* the cells alone make it about 15 soft */
    const float wide = px > 15 ? __builtin_sqrtf((float)(px * px - 15 * 15)) / BH_CELL : 0.2f;
    for (int i = 0; i <= REACH; i++) { part[i] = __builtin_expf(-(float)(i * i) / (2 * wide * wide)); all += i ? 2 * part[i] : part[i]; }
    for (int y = 0; y < BH_SH; y++)
        for (int x = 0; x < BH_SW; x++) {
            uint32_t r = 0, g = 0, b = 0;
            for (int j = 1; j < CELL; j += 3) for (int i = 1; i < CELL; i += 3) {
                const uint32_t p = g_scene[(size_t)(y * CELL + j) * SW + (size_t)(x * CELL + i)];
                r += p >> 16; g += p >> 8 & 255; b += p & 255;
            }
            cell[0][y][x] = (float)r / 25; cell[1][y][x] = (float)g / 25; cell[2][y][x] = (float)b / 25;
        }
    for (int c = 0; c < 3; c++) {
        for (int y = 0; y < BH_SH; y++) for (int x = 0; x < BH_SW; x++) {
            float sum = 0;
            for (int i = -REACH; i <= REACH; i++) sum += part[i < 0 ? -i : i] * cell[c][y][x + i < 0 ? 0 : x + i >= BH_SW ? BH_SW - 1 : x + i];
            across[c][y][x] = sum / all;
        }
        for (int y = 0; y < BH_SH; y++) for (int x = 0; x < BH_SW; x++) {
            float sum = 0;
            for (int i = -REACH; i <= REACH; i++) sum += part[i < 0 ? -i : i] * across[c][y + i < 0 ? 0 : y + i >= BH_SH ? BH_SH - 1 : y + i][x];
            cell[c][y][x] = sum / all;
        }
    }
    for (int y = 0; y < BH_SH; y++) for (int x = 0; x < BH_SW; x++) {      /* BT.709, 16 to 235, as bh_rgb() reads it */
        const float r = cell[0][y][x], g = cell[1][y][x], b = cell[2][y][x], l = 0.2126f * r + 0.7152f * g + 0.0722f * b;
        s->luma[y][x] = (uint8_t)(16.5f + l * 219 / 255);
        if (!(y & 1) && !(x & 1)) {
            s->uv[y / 2][x] = (uint8_t)(128.5f + (b - l) / 1.8556f * 224 / 255);
            s->uv[y / 2][x + 1] = (uint8_t)(128.5f + (r - l) / 1.5748f * 224 / 255);
        }
    }
    s->magic = BH_MAGIC;
    s->seq += 2;
    s->at = now;
}

/* What is soft behind Home's buttons. The room moves slowly: ten times a second is enough, and at once when it is new */
enum { SOFT_MS = 100 };
static void behind(int64_t now, int is_new) {
    static bh_small small;
    static int64_t made;
    if (!is_new && now - made < SOFT_MS) return;
    made = now;
    char text[2048];
    g_behind.n = text_of("buttons", text, sizeof text) ? bh_parse(text, now, g_behind.rect) : 0;
    if (!g_behind.n) return;
    g_behind.much = bh_share(text);
    int px = 0;
    const char *at = text_of("room", text, sizeof text) ? strstr(text, "\npx=") : NULL;
    if (at) px = atoi(at + 4);
    soften(&small, px, now);
    if (!bh_take(&g_behind, &small, now)) g_behind.n = 0;
}

/* A recording's small picture, as home_player --picture writes it (rust/home/src/previews.rs). page_small_size() bytes */
enum { SMALL_W = 328, SMALL_H = 184, SMALL_SIZE = 8 + SMALL_W * SMALL_H * 2 };
SHOWN int page_small_size(void) { return SMALL_SIZE; }
SHOWN const uint8_t *page_small(int look, int ms) {
    static uint8_t out[SMALL_SIZE] = { 'T', 'G', 'P', '1', SMALL_W & 255, SMALL_W >> 8, SMALL_H, 0 };
    enum { WIDE = 2 * SMALL_W };
    scene_flight(look, ms, g_scene, WIDE, 2 * SMALL_H);
    for (int y = 0; y < SMALL_H; y++) for (int x = 0; x < SMALL_W; x++) {
        const uint32_t *p = g_scene + (size_t)(2 * y) * WIDE + 2 * x, c = half(half(p[0], p[1]), half(p[WIDE], p[WIDE + 1]));
        const uint32_t s = (c >> 19 & 31) << 11 | (c >> 10 & 63) << 5 | (c >> 3 & 31);
        uint8_t *to = out + 8 + 2 * (y * SMALL_W + x);
        to[0] = (uint8_t)s;
        to[1] = (uint8_t)(s >> 8);
    }
    return out;
}

/* `h`: premultiplied, over g_ground_px. soft: what is soft behind its buttons, or NULL */
static void lay(const tg_popup_hdr *h, const bh_t *soft) {
    static uint32_t row[W];
    for (int y = 0; y < h->h; y++) {
        const uint32_t *from = (const uint32_t *)(h + 1) + (size_t)y * (size_t)h->w;
        if (soft && soft->n && h->w == W) {
            memcpy(row, from, sizeof row);
            bh_lay(soft, row, h->y + y);
            from = row;
        }
        uint32_t *to = g_ground_px + (size_t)(h->y + y) * W + h->x;
        for (int x = 0; x < h->w; x++) {
            const uint32_t p = from[x], left = 255 - (p >> 24), under = to[x];
            const uint32_t rb = (under & 0xff00ff) * left + 0x800080, g = (under >> 8 & 0xff) * left + 0x80;
            to[x] = p + ((rb + (rb >> 8 & 0xff00ff)) >> 8 & 0xff00ff) + (((g + (g >> 8)) >> 8) << 8);
        }
    }
}

/* What moves is drawn 60 times a second, and half as often where a picture takes longer than this. A browser's pictures come a little too
 * early or too late: the two waits are shorter than what they are for */
#define DEAR_MS 7.0
enum { EACH_MS = 10, SECOND_MS = 26 };
/* The room stands when nobody has pressed for as long, as Home's flock does (IDLE_MS) */
#define RESTS_MS 120000
/* From here on a landscape has half as many columns, for as long as it is there */
#define SPARE_MS 13.0

/* What is on the screen, R G B A for a canvas; NULL: the same as last time */
SHOWN const uint32_t *page_picture(void) {
    static uint32_t was[4], ground;
    static double moved, takes, room;
    static int look, ms, spares;
    const tg_popup_hdr *home = frame(1), *strip = frame(0);
    const double began = emscripten_get_now();
    const int64_t now = (int64_t)began;
    const uint32_t is[4] = { home ? home->seq : 0, strip ? strip->seq : 0, (uint32_t)g_ground + 1, (uint32_t)g_still };
    const int moves = g_ground == GROUND_FILM ? look != g_film.look || ms != g_film.ms : g_ground != GROUND_DARK && !g_still && !(g_ground == GROUND_ROOM && began - g_touched > RESTS_MS);
    const int is_landscape = g_ground == GROUND_FILM || g_ground == GROUND_ROOM;
    if (!memcmp(is, was, sizeof was) && !(moves && began - moved >= (is_landscape && takes <= DEAR_MS ? EACH_MS : SECOND_MS))) return NULL;
    const int is_new = memcmp(is, was, sizeof was) != 0;
    memcpy(was, is, sizeof was);
    if (g_ground == GROUND_ROOM && moves) room += began - moved < 100 ? began - moved : 100;
    moved = began;
    look = g_film.look;
    ms = g_film.ms;
    if (was[2] != ground) { ground = was[2]; spares = 0; }
    spares |= takes > SPARE_MS;
    scene_spare(spares);
    if (g_ground == GROUND_TEST) test_picture(g_still ? 0 : now);
    else if (g_ground == GROUND_NOISE) noise();
    else if (g_ground == GROUND_FILM) scene_flight(look, ms, g_scene, SW, SH);
    else if (g_ground == GROUND_ROOM) scene_room((int64_t)room, g_scene, SW, SH);
    else memset(g_ground_px, 0, sizeof g_ground_px);
    if (is_landscape) enlarge();
    if (g_ground == GROUND_ROOM) behind(now, is_new);
    if (strip) lay(strip, NULL);
    if (home) lay(home, g_ground == GROUND_ROOM ? &g_behind : NULL);
    for (int i = 0; i < W * H; i++) {
        const uint32_t p = g_ground_px[i];
        g_out[i] = 0xff000000u | (p & 0xff) << 16 | (p & 0xff00) | (p >> 16 & 0xff);
    }
    takes += (emscripten_get_now() - began - takes) / 8;
    return g_out;
}

/* ---- what emscripten's system does not have ------------------------------- */

/* Home tells by locks what runs. All programs are one here, so they count between the open files, as on Linux */
enum { LOCKS = 32 };
static struct { int fd, how; dev_t dev; ino_t ino; } g_lock[LOCKS];

static int is_still(int i) {
    struct stat st;
    return g_lock[i].how && fstat(g_lock[i].fd, &st) == 0 && st.st_dev == g_lock[i].dev && st.st_ino == g_lock[i].ino;
}

int flock(int fd, int how) {
    struct stat st;
    if (fstat(fd, &st) < 0) return -1;
    int own = -1, room = -1;
    const int wants = how & ~LOCK_NB;
    for (int i = 0; i < LOCKS; i++) {
        if (!is_still(i)) { g_lock[i].how = 0; room = i; continue; }
        if (g_lock[i].fd == fd) { own = i; continue; }
        if (wants != LOCK_UN && st.st_dev == g_lock[i].dev && st.st_ino == g_lock[i].ino && (wants == LOCK_EX || g_lock[i].how == LOCK_EX)) {
            errno = EWOULDBLOCK;
            return -1;
        }
    }
    if (own < 0) own = room;
    if (own < 0) { errno = ENOLCK; return -1; }
    g_lock[own].fd = fd;
    g_lock[own].how = wants == LOCK_UN ? 0 : wants;
    g_lock[own].dev = st.st_dev;
    g_lock[own].ino = st.st_ino;
    return 0;
}

/* A card of 128 GB, and as much of the goggles' own storage as they have */
int statvfs(const char *restrict path, struct statvfs *restrict out) {
    struct stat st;
    if (stat(path, &st) < 0) return -1;
    // blocks of 128 KiB: all of them, and the free ones
    const fsblkcnt_t of[3][2] = {{976000, 687000}, {160000, 71000}, {8000, 2100}};
    const fsblkcnt_t *place = of[strstr(path, "/data") ? 1 : strstr(path, "/vendor") ? 2 : 0];
    *out = (struct statvfs){ .f_bsize = 131072, .f_frsize = 131072, .f_blocks = place[0], .f_bfree = place[1], .f_bavail = place[1] };
    return 0;
}

/* A program that runs on the goggles beside Home holds this. For page_let_go() */
SHOWN int page_hold(const char *path) {
    const int fd = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0 || flock(fd, LOCK_EX | LOCK_NB) != 0) perror(path);
    return fd;
}

SHOWN void page_let_go(int fd) {
    if (fd >= 0) close(fd);
}

/* There is one program */
int kill(pid_t pid, int sig) {
    if (pid == getpid() && sig == 0) return 0;
    errno = ESRCH;
    return -1;
}
