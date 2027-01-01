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
#include "soft.h"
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

enum { SW = W / 2, SH = H / 2 };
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
    snprintf(path, sizeof path, "%s/run/%s", root ? root : "", name);
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    const ssize_t got = fd < 0 ? 0 : read(fd, out, n - 1);
    if (fd >= 0) close(fd);
    out[got > 0 ? got : 0] = 0;
    return got > 0;
}

/* The small picture that DJI's video service gives home_over (mods/realview_wide, soft.c), and a receiver itself (its view/panel_blur.h):
 * here from g_scene, whose pixels are 2 px of the screen, or from g_ground_px, where there is no landscape. fine: a cell is 2 px and not 4,
 * as for a small radius on the goggles */
static void small_picture(bh_small *s, int fine, int is_landscape, int64_t now) {
    const int cols = fine ? SW : SW / 2, rows = fine ? SH : SH / 2;
    const uint32_t *all = is_landscape ? g_scene : g_ground_px;
    const int wide = is_landscape ? SW : W, step = wide / cols, other = step / 2;
    for (int y = 0; y < rows; y++)
        for (int x = 0; x < cols; x++) {
            const uint32_t *at = all + (size_t)(y * step) * (size_t)wide + x * step;
            const uint32_t p = half(half(at[0], at[other]), half(at[other * wide], at[other * wide + other]));
            const int r = p >> 16 & 255, g = p >> 8 & 255, b = p & 255;     /* BT.709, 16 to 235, as bh_rgb() reads it */
            s->luma[y][x] = (uint8_t)(16 + ((47 * r + 157 * g + 16 * b + 128) >> 8));
            if ((y | x) & 1) continue;
            s->uv[y / 2][x] = (uint8_t)(128 + ((-26 * r - 86 * g + 112 * b + 128) >> 8));
            s->uv[y / 2][x + 1] = (uint8_t)(128 + ((112 * r - 102 * g - 10 * b + 128) >> 8));
        }
    s->magic = BH_MAGIC;
    s->cell = W / cols;
    s->cols = cols;
    s->seq += 2;
    s->at = now;
}

/* Where Home's one panel lies over a receiver's picture, as the receivers read it (run/radio/behind: view/panel_blur.h). How many */
static int panel_of(const char *text, int64_t now, bh_rect *out, int *px) {
    int level = 0;
    bh_rect b = { 0 };
    *px = 0;
    char word[160];
    const char *at = strstr(text, "at=");
    if (!at || sscanf(text, "level=%d px=%d x=%d y=%d w=%d h=%d r=%d", &level, px, &b.x, &b.y, &b.w, &b.h, &b.r) != 7 || level <= 0) return 0;
    snprintf(word, sizeof word, "rect=%d,%d,%d,%d,%d\npx=%d\n%s", b.x, b.y, b.w, b.h, b.r, *px, at);
    uint32_t page;
    return bh_parse(word, now, out, px, &page);
}

/* What is blurred behind Home's buttons over the room, and behind its panel over a receiver's picture. At once when Home's page is new.
 * The room moves slowly: ten times a second is enough. What a receiver shows is soft in step with it, and half as often where that is dear */
enum { SOFT_MS = 100, SELDOM_MS = 50, FINE_PX = 4 };
static void behind(int64_t now, int is_new, int is_landscape, int is_dear, uint32_t shown) {
    static bh_small small;
    static uint32_t of;                 /* Home's page that the places were said for */
    static int which;
    static int64_t made;
    if (!is_new && now - made < (g_ground == GROUND_ROOM ? SOFT_MS : is_dear ? SELDOM_MS : 0)) return;
    made = now;
    char text[2048];
    uint32_t page;                      /* its page is always the one that is shown next: nothing to wait for */
    if (g_ground == GROUND_ROOM) g_behind.n = text_of("display/buttons", text, sizeof text) ? bh_parse(text, now, g_behind.rect, &g_behind.px, &page) : 0;
    else {
        /* Home takes its word back a moment before its panel goes: until then nothing sharp is seen through it */
        const int stays = g_behind.n && which == g_ground && shown && shown == of;
        bh_rect rect;
        int px;
        if (text_of("radio/behind", text, sizeof text) && panel_of(text, now, &rect, &px)) { g_behind.n = 1; g_behind.rect[0] = rect; g_behind.px = px; }
        else if (!stays) g_behind.n = 0;
    }
    if (!g_behind.n) return;
    of = shown;
    which = g_ground;
    small_picture(&small, g_behind.px <= FINE_PX, is_landscape, now);
    if (bh_take(&g_behind, &small, now)) bh_blur(&g_behind);
    else g_behind.n = 0;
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

/* `h`: premultiplied, over g_ground_px */
static void lay(const tg_popup_hdr *h) {
    for (int y = 0; y < h->h; y++) {
        uint32_t *to = g_ground_px + (size_t)(h->y + y) * W + h->x;
        soft_over(to, (const uint32_t *)(h + 1) + (size_t)y * (size_t)h->w, to, h->w);
    }
}

/* What moves is drawn 60 times a second, and half as often where a picture takes longer than this. A browser's pictures come a little too
 * early or too late: the two waits are shorter than what they are for */
#define DEAR_MS 7.0
enum { EACH_MS = 10, SECOND_MS = 26 };
/* The room stands when nobody has pressed for two minutes */
#define RESTS_MS 120000
/* From here on a landscape has half as many columns, for as long as it is there */
#define SPARE_MS 13.0
/* And from here on what is soft over a receiver's picture is made for every second one */
#define SOFT_DEAR_MS 20.0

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
    if (g_ground != GROUND_DARK) behind(now, is_new, is_landscape, takes > SOFT_DEAR_MS, is[0]);
    if (home && g_ground != GROUND_DARK) for (int y = 0; y < H; y++) soft_row(&g_behind, g_ground_px + (size_t)y * W, y);
    if (strip) lay(strip);
    if (home) lay(home);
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
