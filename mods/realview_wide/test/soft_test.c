/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* soft.c with a made-up display and 2D unit. One case per process: ./soft_test N, without N all of them. */
#include <assert.h>
#include <stdarg.h>
#include <sys/stat.h>
#include <sys/wait.h>
static char g_heap[80];
#define HEAP g_heap
#define HANGS 3000
#define LEAVE 800
#define AGE_S 2
#define HOLD 60                                                 /* a busy computer again */
#define SLOW 80
#include <errno.h>
#include <fcntl.h>
static int g_full;                                              /* no room for a file */
static int room(int fd, off_t at, off_t len) { return g_full ? ENOSPC : posix_fallocate(fd, at, len); }
#define posix_fallocate room
#include "../soft.c"

enum { DJIS = 5 };
static struct { uint8_t desc[DESC] __attribute__((aligned(16))); uint8_t *px; int with_display, back; } g_dji[DJIS];
static _Atomic int g_slow_ms, g_refuse, g_refuse_wide, g_refusals, g_slow_now;       /* g_refuse_wide: only pictures of that width */
static int g_disp;
static bool g_no_memory;
static void *g_queue[2];                                        /* on the panel, and the one before it */
/* As libduml_hal.so 01.00.1600 keeps them (at 0x1d0, 0x1d8 and 0x1e0 of a plane): two functions, and one `user` for both, so the
 * registration that comes last says it for the other one, too */
static soft_told_fn g_popped, g_seen;
static char g_file[64], g_drones[8];
static void *g_user, *g_sink = g_file;                          /* the sink that is to hear of it */
static uint32_t g_number;                                       /* the sink's own count of its pictures, F_NUMBER */

static uint32_t get(const void *d, int at) { uint32_t v; memcpy(&v, (const uint8_t *)d + at, sizeof v); return v; }
static uint8_t *pixels(const void *d) { uint8_t *p; memcpy(&p, (const uint8_t *)d + F_MEM, sizeof p); return p; }

/* As libduml_hal.so: only names that this process has, and `out` is left alone with any other. These are dji_media_server's */
static const char *g_memory = "/dev/rm_ion";
static int dev_open(const char *n, const uint64_t *z, void **out) {
    (void)z;
    if (strcmp(n, "/dev/dji_c2d0") && strcmp(n, g_memory)) return -0x3ef;
    *out = &g_disp;
    return -0x3ec;
}
static int dev_start(void *d, const uint64_t *z) { (void)d; (void)z; return 0; }
enum { LARGE = STRIDE * H * 3 / 2 };
static _Atomic int g_taken, g_given;                            /* large ones */
static int g_most = 1000;                                       /* so many large ones there is room for */
static _Atomic int g_slow_memory, g_no_give;                    /* ms for each large one; none can be given back */
static int mem_get(void *d, void **m, uint32_t n, uint32_t a, uint32_t b, uint32_t c) {
    (void)d; (void)a; (void)b; (void)c;
    if (g_no_memory || (n == LARGE && g_taken - g_given >= g_most)) return -1;
    if (n == LARGE) usleep((useconds_t)g_slow_memory * 1000);
    *m = calloc(1, n);
    g_taken += n == LARGE;
    return 0;
}
/* Not one that the display has. What reads it later is found by the address checker */
static int mem_give(void *m) {
    for (int i = 0; i < 2; i++) if (g_queue[i]) { void *of; memcpy(&of, (const uint8_t *)g_queue[i] + F_MEM, sizeof of); assert(of != m); }
    if (g_no_give) return -1;
    free(m);
    g_given++;
    return 0;
}
static void heap_says(long long free_) {
    FILE *f = fopen(g_heap, "w");
    assert(f);
    fprintf(f, "total\n free size: %lld\n", free_);
    fclose(f);
}
static int mem_show(void *m, void **va) { *va = m; return 0; }
static int make(void *d, const uint8_t *c, void **out) { (void)d; assert(c[1] == 1 && c[2] == 1); *out = &g_disp; return 0; }

/* One part of a picture: the mean when it gets smaller, the nearest when larger */
static void scale(const uint8_t *from, int fw, int fh, int fs, uint8_t *to, int tw, int th, int ts, int gap) {
    if (tw > fw) {
        for (int y = 0; y < th; y++) {
            if (y && y * fh / th == (y - 1) * fh / th) for (int x = 0; x < tw; x += gap == 1 ? tw : 1) {
                if (gap == 1) memcpy(to + y * ts, to + (y - 1) * ts, (size_t)tw);
                else to[y * ts + x * gap] = to[(y - 1) * ts + x * gap];
            } else for (int x = 0; x < tw; x++) to[y * ts + x * gap] = from[y * fh / th * fs + x * fw / tw * gap];
        }
        return;
    }
    for (int y = 0; y < th; y++)
        for (int x = 0; x < tw; x++) {
            const int x0 = x * fw / tw, x1 = (x + 1) * fw / tw > x0 ? (x + 1) * fw / tw : x0 + 1, y0 = y * fh / th, y1 = (y + 1) * fh / th > y0 ? (y + 1) * fh / th : y0 + 1;
            long sum = 0, n = 0;
            for (int v = y0; v < y1; v += 9) for (int u = x0; u < x1; u += 9, n++) sum += from[v * fs + u * gap];
            to[y * ts + x * gap] = (uint8_t)(sum / n);
        }
}

static int which(const void *frame) { for (int i = 0; i < DJIS; i++) if (g_dji[i].desc == frame) return i; return -1; }

static int unit(void *inst, void *arg) {
    const job *j = arg;
    const void *f = j->from[0].frame, *t = j->out;
    (void)inst;
    if (g_refuse) return -5;
    if (g_refuse_wide && (int)get(t, F_W) == g_refuse_wide) { g_refusals++; return -5; }
    if (g_slow_ms >= 2000 && which(f) >= 0) g_slow_now = 1;
    usleep((useconds_t)g_slow_ms * 1000);
    for (int i = 0; i < DJIS; i++) assert(t != g_dji[i].desc);
    const int fw = (int)get(f, F_W), fh = (int)get(f, F_H), fs = (int)get(f, F_STRIDE), tw = (int)get(t, F_W), th = (int)get(t, F_H), ts = (int)get(t, F_STRIDE);
    scale(pixels(f), fw, fh, fs, pixels(t), tw, th, ts, 1);
    for (int c = 0; c < 2; c++) scale(pixels(f) + get(f, F_UV_OFF) + c, fw / 2, fh / 2, fs, pixels(t) + get(t, F_UV_OFF) + c, tw / 2, th / 2, ts, 2);
    return 0;
}

static const struct soft_hal HAL = { dev_open, dev_start, mem_get, mem_show, mem_give, make, unit };

static int reg_pop(void *d, uint8_t p, soft_told_fn f, void *u) { (void)d; (void)p; g_popped = f; g_user = u; return 0; }
static int reg_seen(void *d, uint8_t p, soft_told_fn f, void *u) { (void)d; (void)p; g_seen = f; g_user = u; return 0; }

/* DJI's sink: only its own pictures, each once */
static int sink_back(void *d, int8_t p, void *frame, void *user) {
    const int i = which(frame);
    assert(d == &g_disp && p == 4 && user == g_sink && i >= 0 && g_dji[i].with_display);
    g_dji[i].with_display = 0;
    g_dji[i].back++;
    return 7;
}
/* The library hands over a copy, whose address says nothing. The sink goes by the number in it */
static int sink_seen(void *d, int8_t p, void *frame, void *user) {
    assert(d == &g_disp && p == 4 && user == g_sink && get(frame, F_NUMBER) == g_number);
    return 8;
}

static int g_buttons, g_px;
static void say_level(int level, int64_t at) {
    char tmp[80];
    snprintf(tmp, sizeof tmp, "%s.new", g_file);
    FILE *f = fopen(tmp, "w");
    assert(f);
    fprintf(f, "level=%d\n", level);
    if (g_buttons) fprintf(f, "buttons=%d\n", g_buttons);
    fprintf(f, "at=%lld\n", (long long)at);
    if (g_px) fprintf(f, "over=1\npx=%d\n", g_px);
    fclose(f);
    assert(rename(tmp, g_file) == 0);
}

static void open_view(void) {
    assert(soft_register(&g_disp, 4, false, sink_back, &g_file, reg_pop) == 0);
    assert(soft_register(&g_disp, 4, true, sink_seen, &g_file, reg_seen) == 0);
}

/* The display takes one, shows it at once and gives the one before the last back */
static void display(void *shown) {
    if (g_queue[1]) assert(g_popped(&g_disp, 4, g_queue[1], g_user) == 7);
    g_queue[1] = g_queue[0];
    g_queue[0] = shown;
    uint8_t copy[DESC] __attribute__((aligned(16)));
    memcpy(copy, shown, sizeof copy);
    assert(g_seen(&g_disp, 4, copy, g_user) == 8);
}

static bool g_wants;
/* A picture of DJI's comes. 1: a soft one of ours is shown. Never a sharp one while there is a fresh soft one, however slow the
 * computer is that runs this */
static int come(int i, uint32_t seen_w) {
    assert(!g_dji[i].with_display);
    pthread_mutex_lock(&g_mu);
    const bool fresh = g_wants && g_state == BEGUN && g_last.picture >= 0 && now_ms() - g_last.at < OLD_MS / 2;
    pthread_mutex_unlock(&g_mu);
    put(g_dji[i].desc, F_NUMBER, ++g_number);
    const int64_t a = now_ms();
    void *shown = soft_instead(&g_disp, 4, g_dji[i].desc, seen_w, 264, -2);
    const int64_t took = now_ms() - a;
    assert(took < 100 && (!fresh || took > OLD_MS / 4 || g_state == OFF || shown != g_dji[i].desc));
    g_dji[i].with_display = 1;
    display(shown);
    return shown != g_dji[i].desc;
}

static int run(int n, uint32_t seen_w, int level) {
    static int at;
    int soft = 0;
    for (int i = 0; i < n; i++, at++) {
        if (level >= 0) say_level(level, now_ms());
        g_wants = level > 0;
        while (g_dji[at % DJIS].with_display) at++;             /* another case has had a turn of its own */
        soft += come(at % DJIS, seen_w);
        usleep(16000);
    }
    return soft;
}

static void until_soft(uint32_t seen_w, int level) { for (int i = 0; !run(1, seen_w, level); i++) {
        if (i >= 1500 || g_state == OFF) fprintf(stderr, "state %d after %d pictures\n", g_state, i);
        assert(i < 1500 && g_state != OFF);
    }
}

static bool g_stays;                                             /* the display does not release its plane */
static void close_view(void) {
    soft_leave(&g_disp, 4);
    for (int i = 1; i >= 0; i--) if (g_queue[i]) g_popped(&g_disp, 4, g_queue[i], g_user);
    g_queue[0] = g_queue[1] = NULL;
    soft_gone(&g_disp, 4, !g_stays);
    for (int i = 0; i < DJIS; i++) assert(!g_dji[i].with_display);
    for (int i = 0; i < COVERS; i++) assert(!g_cover[i].out);
    for (int i = 0; i < PICTURES; i++) assert(!g_large[i].out);
}

/* Why it is never soft again: a slow computer, or a fault */
static void say(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    fputc('\n', stderr);
}

static void begin_all(void) {
    snprintf(g_file, sizeof g_file, "/tmp/soft-test-%d", (int)getpid());
    snprintf(g_heap, sizeof g_heap, "%s_heap", g_file);
    heap_says(200000000);
    for (int i = 0; i < DJIS; i++) {
        uint8_t *p = g_dji[i].px = malloc(STRIDE * H * 3 / 2);
        describe(g_dji[i].desc, p, W, H, STRIDE);
        /* the left half dark, then lighter; from 1392 on it is no picture: garbage */
        for (int y = 0; y < H * 3 / 2; y++) for (int x = 0; x < W; x++) p[y * STRIDE + x] = x >= 1392 ? 255 : y >= H ? 128 : x < W / 2 ? 40 : 100;
    }
    soft_begin(&HAL, say);
    soft_word(g_file);
}

static int luma(int x) { return pixels(g_queue[0])[H / 2 * STRIDE + x]; }

static void plain(void) {                                       /* nobody wants it */
    open_view();
    assert(run(10, W, -1) == 0);
    say_level(2, now_ms() - WORD_MS - 1000);
    assert(run(5, W, -1) == 0 && run(5, W, 0) == 0);
    say_level(2, now_ms() + 100000);
    assert(run(5, W, -1) == 0 && g_state == NEW);
    close_view();
}

static void softened(void) {
    open_view();
    run(10, 1392, 1);
    until_soft(1392, 1);
    run(30, 1392, 1);
    until_soft(1392, 1);
    assert(luma(300) >= 38 && luma(300) <= 43 && luma(W / 2) > 55 && luma(W / 2) < 85 && luma(1300) > 95 && luma(1300) < 102 && luma(1900) < 102);
    for (int i = 0; i < DJIS; i++) assert(g_dji[i].back > 3 && g_dji[i].px[0] == 40 && g_dji[i].px[W / 2] == 100);
    run(20, 1392, 3);
    until_soft(1392, 3);
    /* the last one of the level before is shown until the first of this one is ready */
    for (int i = 0; i < 300 && luma(700) <= 48; i++) until_soft(1392, 3);
    assert(luma(700) > 48 && luma(1300) < 95);                  /* further */
    for (int x = 8; x < W; x++) assert(abs(luma(x) - luma(x - 1)) < 12);
    say_level(0, now_ms());
    assert(run(5, 1392, 0) == 0);
    close_view();
    for (int i = 0; i < 20; i++) {                              /* any number of openings */
        open_view();
        until_soft(1392, 2);
        run(4, 1392, 2);
        close_view();
    }
}

static void slow(void) {                                        /* 60 ms each: the last soft one again, never a sharp one between */
    open_view();
    run(10, W, 2);
    g_slow_ms = 30;
    until_soft(W, 2);
    run(40, W, 2);
    close_view();
}

static bool g_unit_refuses;
static void refused(void) {
    soft_word("");                                              /* never soft: nothing of ours is in between */
    assert(soft_register(&g_disp, 4, false, sink_back, &g_file, reg_pop) == 0 && g_popped == sink_back && g_user == &g_file);
    soft_word(g_file);                                          /* the word comes between the two: never soft then */
    assert(soft_register(&g_disp, 4, true, sink_seen, &g_file, reg_seen) == 0 && g_user == &g_file);
    assert(run(5, W, 2) == 0 && g_state == NEW);
    close_view();
    soft_word(g_file);
    open_view();
    run(10, W, 2);
    until_soft(W, 2);
    void *shown = soft_instead(&g_disp, 4, g_dji[0].desc, W, 0, 0);
    if (shown != g_dji[0].desc) soft_refused(shown);
    usleep(20000);
    until_soft(W, 2);
    if (g_unit_refuses) {
        g_refuse = 1;
        run(30, W, 2);
    } else for (int i = 0; i < 200 && g_state != OFF; i++) {                  /* the display, again and again */
        say_level(2, now_ms());
        if ((shown = soft_instead(&g_disp, 4, g_dji[0].desc, W, 0, 0)) != g_dji[0].desc) soft_refused(shown);
        usleep(20000);
    }
    assert(g_state == OFF && run(5, W, 2) == 0);
    close_view();
}

static void unit_refuses(void) { g_unit_refuses = true; refused(); }

static void hangs(void) {
    open_view();
    run(10, W, 2);
    until_soft(W, 2);
    g_slow_ms = HANGS_MS + 1000;
    for (int i = 0; i < 500 && g_state != OFF; i++) run(1, W, 2);
    assert(g_state == OFF && run(5, W, 2) == 0);
    close_view();
    usleep(1500000);
    g_slow_ms = 0;
    open_view();
    assert(run(5, W, 2) == 0);
    close_view();
}

static void closes_in_time(void) {
    open_view();
    until_soft(W, 2);
    g_slow_ms = 2000;
    while (!g_slow_now) run(1, W, 2);                            /* until it reads one of DJI's slowly */
    const int64_t a = now_ms();
    close_view();
    assert(now_ms() - a < 1000 && g_state == OFF);              /* not the unit's 2 s */
}

/* DJI's pictures as they are, and the tiny one beside them */
static int g_tells_soft, g_tells_sharp, g_tells_none;
static void hear(const char *fmt, ...) {
    g_tells_soft += strstr(fmt, "small picture for behind Home's buttons") != NULL;
    g_tells_sharp += strstr(fmt, "came in while the view was open") != NULL;
    g_tells_none += strstr(fmt, "no file for it") != NULL;
}

static void buttons(void) {
    char path[80];
    static struct tiny t;
    g_buttons = 1;
    soft_begin(&HAL, hear);
    open_view();
    for (int i = 0; i < 1500 && t.seq < 6; i++) {
        assert(run(1, 1392, 0) == 0);
        snprintf(path, sizeof path, "%s_small", g_file);
        const int fd = open(path, O_RDONLY);
        if (fd < 0) continue;
        assert(read(fd, &t, sizeof t) == sizeof t);
        close(fd);
    }
    assert(t.seq >= 6 && t.magic == TINY_MAGIC && t.x == 264 && t.y == -2 && now_ms() - t.at < 60000 && !g_have_large);
    /* as it is: its edge is sharp, no matter what Home says about the radius. Beyond what is a picture it goes on as at its end */
    assert(t.cell == T_CELL && t.cols == W / T_CELL);
    for (int y = 0; y < H / T_CELL; y++) for (int x = 0; x < t.cols; x++) assert(t.luma[y][x] == (x < t.cols / 2 ? 40 : 100) && t.uv[y / 2][x] == 128);
    /* a small radius: a finer one */
    g_px = FINE_PX;
    const uint32_t seq = t.seq;
    for (int i = 0; i < 1500 && (t.seq < seq + 6 || t.cell != T_FINE); i++) {
        assert(run(1, 1392, 0) == 0);
        const int fd = open(path, O_RDONLY);
        assert(fd >= 0 && read(fd, &t, sizeof t) == sizeof t);
        close(fd);
    }
    assert(t.cell == T_FINE && t.cols == W / T_FINE);
    for (int y = 0; y < TH; y++) for (int x = 0; x < TW; x++) assert(t.luma[y][x] == (x < TW / 2 ? 40 : 100) && t.uv[y / 2][x] == 128);
    g_px = 0;
    assert(g_tells_soft == 1 && !g_tells_sharp);
    until_soft(1392, 2);                                        /* the whole room after that */
    close_view();
    unlink(path);
}

/* How many come in a second while home_over asks for them `ahead` ms from now. 0: it does not */
static int tinies(struct tiny *t, int64_t ahead) {
    const uint32_t from = t->seq;
    const int64_t end = now_ms() + 1000;
    while (now_ms() < end) { t->hurry = ahead ? now_ms() + ahead : 0; assert(run(1, W, 0) == 0); }
    return (int)(t->seq - from) / 2;
}

/* While something moves behind the buttons, home_over asks for more of them. What it asks for is not believed when it is far off */
static void hurries(void) {
    char path[80];
    snprintf(path, sizeof path, "%s_small", g_file);
    g_buttons = 1;
    open_view();
    int fd = -1;
    for (int i = 0; i < 1500 && fd < 0; i++) { assert(run(1, W, 0) == 0); fd = open(path, O_RDWR); }
    struct tiny *t = mmap(NULL, sizeof *t, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    assert(fd >= 0 && t != MAP_FAILED);
    const int slow = tinies(t, 0), quick = tinies(t, 400), far = tinies(t, 1000000), past = tinies(t, -5);
    fprintf(stderr, "small pictures in a second: %d, %d, %d, %d\n", slow, quick, far, past);
    assert(slow <= 13 && far <= 13 && past <= 13 && quick >= 40 && quick <= 70);       /* each picture of the cameras */
    g_px = FINE_PX;                                             /* four times as much in each */
    for (int i = 0; i < 1500 && t->cell != T_FINE; i++) assert(run(1, W, 0) == 0);
    const int fine = tinies(t, 400);
    g_px = 0;
    fprintf(stderr, "fine ones in a second: %d\n", fine);
    assert(fine >= 20 && fine <= 34);                           /* each second one */
}

static char g_said[400];
static void keep(const char *fmt, ...) {
    va_list ap;
    if (!strstr(fmt, "behind the picture")) return;
    va_start(ap, fmt);
    vsnprintf(g_said, sizeof g_said, fmt, ap);
    va_end(ap);
}
/* How old the ground is that lies behind the buttons, held against the picture that is on the panel with it. Home's page is on the panel
 * with one from `back` pictures before, and says so */
static void ages(void) {
    char path[80], how[80];
    snprintf(path, sizeof path, "%s_small", g_file);
    snprintf(how, sizeof how, "%s_age", g_file);
    g_buttons = 1;
    soft_begin(&HAL, keep);
    open_view();
    int fd = -1;
    for (int i = 0; i < 1500 && fd < 0; i++) { assert(run(1, W, 0) == 0); fd = open(path, O_RDWR); }
    struct tiny *t = mmap(NULL, sizeof *t, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    assert(fd >= 0 && t != MAP_FAILED);
    for (int i = 0; i < 80; i++) { t->hurry = now_ms() + 400; run(1, W, 0); }
    assert(t->of > 0 && t->of <= now_us() && !g_said[0]);       /* not asked for: nothing is said */
    close(open(how, O_CREAT | O_WRONLY, 0600));
    int64_t came[4] = { 0 };
    for (int i = 0; i < 1500 && !g_said[0]; i++) {
        t->hurry = now_ms() + 400;
        memmove(came + 1, came, sizeof came - sizeof *came);
        came[0] = now_us();
        t->before = t->ours;
        t->ours = came[3];
        __atomic_store_n(&t->ours_at, now_us(), __ATOMIC_RELEASE);
        run(1, W, 0);
    }
    unsigned pictures;
    float seconds, each, most, late;
    assert(sscanf(g_said, "age: %u pictures in %f s; the ground is %f ms behind the picture, %f at most; a picture is on the panel after %f", &pictures, &seconds, &each, &most, &late) == 5);
    fprintf(stderr, "%s\n", g_said);
    assert(pictures >= AGE_S * 40 && seconds >= AGE_S && each >= 45 && each < 75 && most >= each && late >= 0 && late < 20);
    unlink(how);
    unlink(path);
}

/* ---- in step: the ground is laid into the cameras' picture ---------------------------------------------------------------------- */

#include "../../home/over/behind.h"
static void put_places(const char *text) {
    char path[80], tmp[90];
    snprintf(path, sizeof path, "/tmp/buttons");
    snprintf(tmp, sizeof tmp, "%s.new", path);
    FILE *f = fopen(tmp, "w");
    assert(f);
    fprintf(f, "%sat=%lld\n", text, (long long)now_ms());
    fclose(f);
    assert(!rename(tmp, path));
}
/* A picture that no other is like: its number is in it, as a step from dark to light in another column */
static void paint(int i, int turn) {
    uint8_t *p = g_dji[i].px;
    const int at = 300 + turn * 16 % 1200;
    for (int x = 0; x < W; x++) p[x] = x < at ? 40 : 200;
    for (int y = 1; y < H; y++) memcpy(p + y * STRIDE, p, W);
    memset(p + STRIDE * H, 128, STRIDE * H / 2);
}
static int step_at(const uint8_t *row) { int x = 1; while (x < W && (row[x - 1] < 120) == (row[x] < 120)) x++; return x; }

static const char TWO[] = "rect=100,100,1700,200,40\nrect=64,501,1800,303,0\npx=10\n";
static struct tiny *step_begins(void) {
    char path[80];
    snprintf(path, sizeof path, "%s_small", g_file);
    g_buttons = 1;
    put_places(TWO);
    open_view();
    int fd = -1;
    for (int i = 0; i < 1500 && fd < 0; i++) { assert(run(1, W, 0) == 0); fd = open(path, O_RDWR); }
    struct tiny *t = mmap(NULL, sizeof *t, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    assert(fd >= 0 && t != MAP_FAILED && !t->step);
    return t;
}
static int g_i;                                                 /* the one of DJI's that came last */
/* One picture of DJI's: 1 when one of ours is shown in its place */
static const char *g_where = TWO;
static int step_one(struct tiny *t, int n) {
    say_level(0, now_ms());
    put_places(g_where);
    t->wants = now_ms() + 500;
    do g_i = (g_i + 1) % DJIS; while (g_dji[g_i].with_display);
    paint(g_i, n);
    put(g_dji[g_i].desc, F_NUMBER, ++g_number);
    void *shown = soft_instead(&g_disp, 4, g_dji[g_i].desc, W, 0, 0);
    g_dji[g_i].with_display = 1;
    display(shown);
    return shown != g_dji[g_i].desc;
}

/* The ground and what is around it are of one picture, each time, and of the newest one */
static void steps(void) {
    char how[80];
    snprintf(how, sizeof how, "%s_age", g_file);
    soft_begin(&HAL, keep);
    struct tiny *t = step_begins();
    close(open(how, O_CREAT | O_WRONLY, 0600));
    int ours = 0, newest = 0;
    for (int n = 0; n < 200 || !g_said[0]; n++) {
        assert(n < 2000);
        const int is = step_one(t, n), mine = is && n > 20;
        ours += mine;
        const uint8_t *p = pixels(g_queue[0]);
        if (is) {
            const int sharp = step_at(p + 50 * STRIDE), soft = step_at(p + 200 * STRIDE), low = step_at(p + 700 * STRIDE);
            assert(abs(sharp - soft) <= 2 && abs(sharp - low) <= 2);
            assert(p[200 * STRIDE + sharp - 8] > 50 && p[200 * STRIDE + sharp + 8] < 190);     /* it is soft */
            assert(t->step && now_ms() - t->step < 1000);
            newest += mine && sharp == step_at(g_dji[g_i].px);
        }
        usleep(16000);
    }
    fprintf(stderr, "in step: %d with a ground, %d of them the newest; %s\n", ours, newest, g_said);
    assert(ours >= 170 && newest * 10 >= ours * 9);
    assert(strstr(g_said, "the ground is 0.0 ms behind the picture, 0.0 at most"));
    assert(g_dji[0].px[200 * STRIDE + 310] == 40 || g_dji[0].px[200 * STRIDE + 310] == 200);    /* DJI's own is not written into */
    /* Home says the places before its next page is seen: for a moment the ones before count, too */
    g_where = "rect=100,900,1700,100,0\npx=10\n";
    const int64_t since = now_ms();
    int both = 0, one = 0;
    for (int n = 3; n < 60; n++) {
        const int is = step_one(t, n);
        const uint8_t *p = pixels(g_queue[0]);
        const int at = step_at(p + 50 * STRIDE), before = p[200 * STRIDE + at - 8] > 50, after = p[950 * STRIDE + at - 8] > 50;
        if (is && before && after) { both++; assert(now_ms() - since < KEEP_MS + 2 * HOLD_MS + 100); }
        if (is && !before && after) one++;
        usleep(16000);
    }
    assert(both >= 1 && one >= 20);
    /* Home's program wants it no more, or the buttons are gone: DJI's own at once */
    t->wants = 0;
    assert(run(5, W, 0) == 0);
    unlink("/tmp/buttons");
    t->wants = now_ms() + 500;
    assert(run(5, W, 0) == 0);
    /* a picture that does not reach the edges: beside it */
    put_places(TWO);
    t->wants = now_ms() + 500;
    assert(run(5, 1392, 0) == 0);
    const struct { uint32_t w; int32_t x, y; int is; } EDGES[] = { { W, 0, 0, 1 }, { W, -2, -2, 1 }, { 1392, 0, 0, 0 }, { W, 2, 0, 0 }, { W, 0, 2, 0 }, { W, -4, 0, 0 }, { W, 0, -4, 0 } };
    for (size_t n = 0; n < sizeof EDGES / sizeof *EDGES; n++) {
        say_level(0, now_ms());
        put_places(TWO);
        t->wants = now_ms() + 500;
        pthread_mutex_lock(&g_mu);
        assert(in_step(EDGES[n].w, EDGES[n].x, EDGES[n].y, now_ms()) == EDGES[n].is);
        pthread_mutex_unlock(&g_mu);
    }
    close_view();
    unlink(how);
}

/* DJI's thread waits HOLD_MS at most. Then it is the one before, whole; and when it is always so, it is given up until the view closes */
static void steps_late(void) {
    struct tiny *t = step_begins();
    for (int n = 0; n < 40; n++) { step_one(t, n); usleep(16000); }
    assert(g_step.told && !g_step.slow);
    g_slow_ms = (HOLD_MS + 40) / 2;                             /* two jobs of the unit for each */
    int64_t most = 0;
    for (int n = 40; n < 2000 && !g_step.slow; n++) {
        const int64_t a = now_ms();
        const int is = step_one(t, n);
        const int64_t took = now_ms() - a;
        if (took > most) most = took;
        if (is) { const uint8_t *p = pixels(g_queue[0]); assert(abs(step_at(p + 50 * STRIDE) - step_at(p + 200 * STRIDE)) <= 2); }
        usleep(16000);
    }
    fprintf(stderr, "a late one: DJI's thread waited %lld ms at most, %u times the one before again\n", (long long)most, g_step.late);
    assert(g_step.slow && g_step.late && g_state == BEGUN);
    const uint32_t seq = t->seq;
    g_slow_ms = 0;
    for (int n = 0; n < 40; n++) { assert(!step_one(t, n)); usleep(16000); }
    assert(t->seq > seq + 4);                                   /* the small one again, for beside it */
    close_view();
    open_view();
    int is = 0;
    for (int n = 0; n < 40; n++) { is += step_one(t, n); usleep(16000); }
    assert(is > 20);
    close_view();
}

/* Each one ready a little after HOLD_MS, and still under SLOW_MS: every picture would be the one before. Given up, too */
static void steps_just_late(void) {
    struct tiny *t = step_begins();
    for (int n = 0; n < 40; n++) { step_one(t, n); usleep(16000); }
    assert(g_step.told && !g_step.slow);
    const int own = (int)g_step.took;
    assert(own < HOLD_MS);
    g_slow_ms = ((HOLD_MS + SLOW_MS) / 2 - own + 1) / 2;
    int n = 0;
    while (n < 400 && !g_step.slow) { step_one(t, n++); usleep(16000); }
    fprintf(stderr, "just late: given up after %d pictures, %.1f ms for one, %u late\n", n, g_step.took, g_step.late);
    assert(g_step.slow && g_state == BEGUN);
    g_slow_ms = 0;
    for (n = 0; n < 40; n++) { assert(!step_one(t, n)); usleep(16000); }
    close_view();
}

/* The view closes while DJI's thread waits: no cover, which nobody would give back */
static void *closes_meanwhile(void *arg) {
    usleep(20000);
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < CALLS; i++) g_call[i].gone = true;
    pthread_mutex_unlock(&g_mu);
    return arg;
}
static void *once(struct tiny *t) {
    say_level(0, now_ms());
    put_places(g_where);
    t->wants = now_ms() + 500;
    do g_i = (g_i + 1) % DJIS; while (g_dji[g_i].with_display);
    return soft_instead(&g_disp, 4, g_dji[g_i].desc, W, 0, 0);
}
static void steps_closed(void) {
    struct tiny *t = step_begins();
    for (int n = 0; n < 40; n++) { step_one(t, n); usleep(16000); }
    assert(g_step.told && !g_step.slow);
    usleep(50000);
    g_slow_ms = 100;
    pthread_t o;
    assert(pthread_create(&o, NULL, closes_meanwhile, NULL) == 0);
    void *shown = once(t);
    pthread_join(o, NULL);
    assert(shown == g_dji[g_i].desc);
    close_view();
}

/* Beside it for a moment, then in step again: none from before that, however busy the unit is */
static void steps_again(void) {
    struct tiny *t = step_begins();
    for (int n = 0; n < 40; n++) { step_one(t, n); usleep(16000); }
    assert(g_step.told && !g_step.slow);
    t->wants = 0;
    assert(run(1, W, 0) == 0);
    usleep(50000);
    g_slow_ms = 60;
    assert(once(t) == g_dji[g_i].desc);
    g_slow_ms = 0;
    usleep(200000);
    int is = 0;
    for (int n = 0; n < 40; n++) { is += step_one(t, n); usleep(16000); }
    assert(is > 20);
    close_view();
}

static int steps_of(struct tiny *t, int n) { int is = 0; while (n--) { is += step_one(t, n); usleep(16000); } return is; }
static void soon(int ms) { usleep((useconds_t)ms * 1000); }
/* The switch of the bench */
static void may(bool on) {
    char path[sizeof g_file + 8];
    snprintf(path, sizeof path, "%s_give", g_file);
    FILE *f = on ? fopen(path, "w") : NULL;
    assert(!on || f);
    if (f) fclose(f); else unlink(path);
}
/* As delivered: whatever happens, DJI's mem_free is never called, and it is no more memory with each view */
static void stays(void) {
    struct tiny *t = step_begins();
    for (int turn = 0; turn < 4; turn++) {
        assert(steps_of(t, 40) > 20 && g_taken == PICTURES);
        close_view();
        soon(GIVE_MS * 2);
        assert(g_have_large && !g_given && !g_closed_at);
        open_view();
    }
    may(true);                                                  /* what is there already goes, too, with the next view */
    close_view();
    for (int i = 0; i < 60 && g_given < PICTURES; i++) soon(50);
    assert(g_given == PICTURES);
    may(false);
    open_view();
    assert(steps_of(t, 40) > 20 && g_taken == PICTURES * 2);
    close_view();
    soon(GIVE_MS * 2);
    assert(g_given == PICTURES && g_have_large);
}
static void some_stay(void) {
    struct tiny *t = step_begins();
    g_most = 2;
    for (int turn = 0; turn < 3; turn++) {
        assert(!steps_of(t, 40) && g_taken == 2 && !g_given && g_step.never && g_state == BEGUN);
        close_view();
        soon(GIVE_MS * 2);
        open_view();
    }
    assert(!g_given && g_taken == 2);
    close_view();
}
/* The large ones go a while after the view has closed, not before, and not when it is open again by then */
static void given_back(void) {
    struct tiny *t = step_begins();
    may(true);
    assert(steps_of(t, 40) > 20 && g_taken == PICTURES);
    soon(GIVE_MS * 2);                                          /* no picture comes: it is still open */
    assert(!g_given);
    for (int turn = 1; turn < 4; turn++) {
        close_view();
        soon(GIVE_MS / 4);
        assert(g_given == PICTURES * (turn - 1));
        open_view();
        soon(GIVE_MS * 2);
        assert(g_given == PICTURES * (turn - 1) && steps_of(t, 20) > 10 && g_taken == PICTURES * turn);
        close_view();
        for (int i = 0; i < 100 && g_given < PICTURES * turn; i++) soon(50);
        assert(g_given == PICTURES * turn && !g_have_large && g_state == BEGUN);
        open_view();
        assert(steps_of(t, 40) > 20 && g_taken == PICTURES * (turn + 1));
    }
    soon(OLD_MS);                                               /* the last one in step is no soft room */
    until_soft(W, 2);                                           /* the whole room with them */
    close_view();
}

/* 64 MB have to stay free: else the ground is laid beside the picture, until the view closes */
static void too_little(void) {
    struct tiny *t = step_begins();
    const long long least = KEEP_FREE + (long long)PICTURES * LARGE;
    const long long AT[] = { least - 1, -1 };
    for (int n = 0; n < 2; n++) {
        if (AT[n] < 0) unlink(g_heap); else heap_says(AT[n]);
        const uint32_t seq = t->seq;
        assert(!steps_of(t, 40) && !g_taken && g_state == BEGUN && !g_step.never && t->seq > seq + 4);
        assert(run(10, W, 2) == 0 && g_state == BEGUN);         /* nor the whole room */
        heap_says(least);
        assert(!steps_of(t, 10) && !g_taken);
        close_view();
        open_view();
    }
    assert(steps_of(t, 40) > 20 && g_taken == PICTURES);
    close_view();
}

/* The view closes while they are being taken: they go, too */
static void closed_meanwhile(void) {
    struct tiny *t = step_begins();
    may(true);
    g_slow_memory = 100;
    step_one(t, 0);
    soon(50);
    close_view();
    for (int i = 0; i < 60 && g_given < PICTURES; i++) soon(50);
    assert(g_taken == PICTURES && g_given == PICTURES && !g_have_large);
    /* and too little then says nothing of the next view */
    g_slow_memory = 0;
    open_view();
    assert(steps_of(t, 40) > 20);
    close_view();
}

/* The display keeps its plane, or the unit has refused one: somebody may still have them. They stay, and it is no more with each view */
static void kept(void) {
    struct tiny *t = step_begins();
    may(true);
    assert(steps_of(t, 40) > 20);
    g_stays = true;
    close_view();
    g_stays = false;
    for (int turn = 0; turn < 3; turn++) {
        soon(GIVE_MS * 2);
        open_view();
        assert(steps_of(t, 40) > 20 && g_taken == PICTURES && !g_given);
        close_view();
    }
}
static void kept_after_a_refusal(void) {
    struct tiny *t = step_begins();
    may(true);
    assert(steps_of(t, 40) > 20);
    g_refuse_wide = W;
    steps_of(t, 5);
    close_view();
    soon(GIVE_MS * 3);
    assert(g_taken == PICTURES && !g_given && g_step.never);
}

/* None can be given back: it happens once, whatever is asked for later */
static void none_goes(void) {
    struct tiny *t = step_begins();
    may(true);
    g_no_give = 1;
    for (int turn = 0; turn < 3; turn++) {
        steps_of(t, 40);
        soon(OLD_MS);                                           /* the last one in step is no soft room */
        run(20, W, 2);                                          /* the whole room needs them, too */
        close_view();
        soon(GIVE_MS * 2);
        open_view();
    }
    assert(g_taken == PICTURES && !g_given && g_state == BEGUN);
    close_view();
}

/* There is room for some of them only: these go back at once */
static void not_all(void) {
    struct tiny *t = step_begins();
    may(true);
    g_most = 2;
    assert(!steps_of(t, 40) && g_taken == 2 && g_given == 2 && g_step.never && g_state == BEGUN);
    close_view();
}

/* The unit makes no copy: the small one as before, and nothing else is given up */
static void steps_refused(void) {
    struct tiny *t = step_begins();
    g_refuse_wide = W;
    for (int n = 0; n < 60; n++) { assert(!step_one(t, n)); usleep(16000); }
    assert(g_step.never && g_state == BEGUN && g_refusals == 1 && t->seq > 10);
    close_view();
}
static void steps_no_memory(void) {
    struct tiny *t = step_begins();
    g_no_memory = true;
    for (int n = 0; n < 60; n++) { assert(!step_one(t, n)); usleep(16000); }
    assert(g_step.never && g_state == BEGUN && t->seq > 10);
    close_view();
}

/* The ground, pixel for pixel against the one that Home's program lays beside the picture; and nothing outside the buttons */
static void lays(void) {
    static uint8_t small[512 * G_ROWS * 3 / 2], to[STRIDE * H * 3 / 2], was[sizeof to];
    static bh_t b;
    static g_places is;
    assert(!g_parse("rect=1,1,50,50,0\npx=9\n", 1000, &is) && !g_parse("rect=1,1,50,50,0\npx=9\nat=1000\n", 1000 + G_WORD_MS + 1, &is) && !g_parse("rect=1,1,50,50,0\nat=1000\n", 1000, &is));
    assert(g_parse("rect=1,1,50,20,90\nrect=1920,1,5,5,0\nrect=1,1,-1,5,0\npx=99\npage=8\nat=1000\n", 1000, &is) == 1 && is.px == G_MOST && is.rect[0].r == 10);
    srand(7);
    for (int turn = 0; turn < 60; turn++) {
        const int px = 3 + turn % 13;
        for (int y = 0; y < G_ROWS * 3 / 2; y += 6) for (int x = 0; x < 480; x += 8) {
            const int c = y < G_ROWS ? 30 + rand() % 200 : 120 + rand() % 17;
            for (int v = 0; v < 6 && y + v < G_ROWS * 3 / 2; v++) memset(small + (y + v) * 512 + x, c, 8);
        }
        char text[300];
        int n = snprintf(text, sizeof text, "px=%d\n", px);
        for (int i = 0; i < 1 + turn % 4; i++) n += snprintf(text + n, sizeof text - (size_t)n, "rect=%d,%d,%d,%d,%d\n", rand() % 1800 - 60, rand() % 1000 - 60, 40 + rand() % 900, 40 + rand() % 500, rand() % 41);
        snprintf(text + n, sizeof text - (size_t)n, "at=1000\n");
        uint32_t page;
        assert(g_parse(text, 1000, &is) == bh_parse(text, 1000, b.rect, &b.px, &page) && is.n > 0);
        b.n = is.n;
        b.cell = G_CELL;
        for (int y = 0; y < G_ROWS; y++) memcpy(b.cells[0][y], small + y * 512, 480);
        for (int y = 0; y < G_ROWS / 2; y++) for (int x = 0; x < 240; x++) for (int c = 0; c < 2; c++) b.cells[1 + c][y][x] = small[(G_ROWS + y) * 512 + 2 * x + c];
        bh_blur(&b);
        memset(to, 7, sizeof to);
        g_lay(is.rect, is.n, is.px, small, 512, to, to + STRIDE * H, STRIDE);
        long off = 0, many = 0;
        int most = 0;
        for (int y = 0; y < H; y++) {
            static uint32_t row[W];
            memset(row, 0, sizeof row);
            bh_lay(&b, row, y);
            for (int x = 0; x < W; x++) {
                const uint8_t l = to[y * STRIDE + x];
                if (!(row[x] >> 24)) { assert(l == 7); continue; }
                if (row[x] >> 24 < 254 || l == 7) continue;     /* the edge of a corner: whole here, a part there */
                const uint8_t *uv = to + STRIDE * H + y / 2 * STRIDE + (x & ~1);
                if (uv[0] == 7) continue;
                const uint32_t rgb = bh_rgb(l, uv[0], uv[1]);
                for (int c = 0; c < 24; c += 8) { const int d = abs((int)(rgb >> c & 255) - (int)(row[x] >> c & 255)); off += d; many++; if (d > most) most = d; }
            }
        }
        if (getenv("SHOW")) printf("%d px: off by %.2f, %d at most\n", px, (double)off / (double)many, most);
        assert(many > 1000 && (double)off / (double)many < 1.6 && most <= 14);
    }
    /* corners: no pixel outside, and all but the edge inside. With an odd place the colours stay inside, too */
    memset(small, 99, sizeof small);
    memset(to, 7, sizeof to);
    memcpy(was, to, sizeof to);
    g_lay(&(g_rect){ 101, 101, 301, 201, 40 }, 1, 10, small, 512, to, to + STRIDE * H, STRIDE);
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        const int in = x >= 101 && x < 402 && y >= 101 && y < 302;
        const int cx = x < 141 ? 140 - x : x >= 362 ? x - 362 : 0, cy = y < 141 ? 140 - y : y >= 262 ? y - 262 : 0;
        assert((to[y * STRIDE + x] == 99) == (in && cx * cx + cy * cy <= 1600));
    }
    for (int y = H; y < H * 3 / 2; y++) for (int x = 0; x < W; x++) if (to[y * STRIDE + x] != 7) assert(x >= 102 && x < 402 && (y - H) * 2 >= 100 && (y - H) * 2 < 302);
    /* what it takes, for the log */
    const g_rect tile[] = { { 90, 196, 416, 284, 24 }, { 530, 196, 416, 284, 24 }, { 970, 196, 416, 284, 24 }, { 1410, 196, 416, 284, 24 }, { 90, 510, 416, 284, 24 }, { 530, 510, 416, 284, 24 } };
    const int64_t a = now_us();
    for (int i = 0; i < 50; i++) g_lay(tile, 6, 10, small, 512, to, to + STRIDE * H, STRIDE);
    fprintf(stderr, "a ground for a third of the screen: %.2f ms on this computer\n", (double)(now_us() - a) / 50e3);
}

/* The 2D unit makes no picture of the finer size: the other one instead, and nothing is switched off */
static void no_fine(void) {
    char path[80];
    static struct tiny t;
    snprintf(path, sizeof path, "%s_small", g_file);
    g_buttons = 1;
    g_px = 1;
    g_refuse_wide = TW;
    open_view();
    for (int i = 0; i < 1500 && t.seq < 12 && g_state != OFF; i++) {
        assert(run(1, 1392, 0) == 0);
        const int fd = open(path, O_RDONLY);
        if (fd < 0) continue;
        assert(read(fd, &t, sizeof t) == sizeof t);
        close(fd);
    }
    assert(g_state == BEGUN && t.seq >= 12 && t.cell == T_CELL && t.cols == W / T_CELL && g_refusals == 1);
    until_soft(1392, 2);                                        /* and the whole room */
    close_view();
    unlink(path);
}

/* What Home says, and how the whole room is spread */
static void home_says(void) {
    int before = 1000;
    bool buttons, over;
    for (int level = 0; level <= 3; level++) for (int px = 0; px <= 60; px += 30) {
        g_buttons = level;
        g_px = px;
        say_level(0, now_ms());
        assert(wanted(now_ms(), &buttons, &over) == 0 && buttons == (level > 0) && over == (px != 0));
    }
    assert(fall(0) == 1 && fall(4.5f) > 0.0111f && fall(4.5f) < 0.01112f && fall(18) > 1.5e-8f && fall(18) < 1.55e-8f && fall(1e9f) == 0);
    static uint8_t px[S_STRIDE * SH];
    for (int far = CELL / 3; far <= 60; far += 5) {
        for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) px[y * S_STRIDE + x] = x < SW / 2 ? 0 : 200;
        spread(px, SW, SH, 1, SW, (float)far / CELL);
        const int step = px[S_STRIDE * 9 + SW / 2] - px[S_STRIDE * 9 + SW / 2 - 1];
        assert(step <= before && step > 0 && (far > 10 || step > 190) && (far < 60 || step < 50) && px[0] == 0 && px[SW - 1] == 200);
        before = step;
    }
}

/* The view was open before this part came in: nobody tells it what the display is done with */
static void unheard(void) {
    g_buttons = 2;
    soft_begin(&HAL, hear);
    say_level(0, now_ms());
    for (int i = 0; i < 3; i++) assert(soft_instead(&g_disp, 4, g_dji[i].desc, W, 0, 0) == g_dji[i].desc);
    assert(g_state == NEW && g_tells_sharp == 1 && !g_tells_soft);
}

/* No file for the tiny one: the buttons stay as they are, the whole room can still be soft */
static void no_file(void) {
    char path[80], in[90];
    snprintf(path, sizeof path, "%s_small.new", g_file);
    snprintf(in, sizeof in, "%s/in", path);
    assert(mkdir(path, 0700) == 0 && mkdir(in, 0700) == 0);
    g_buttons = 2;
    open_view();
    assert(run(60, W, 0) == 0 && g_state == BEGUN && !g_tiny);
    until_soft(W, 2);
    close_view();
    assert(rmdir(in) == 0 && rmdir(path) == 0);
}

/* The storage is full: the same, said once, and nothing is left of the file */
static void no_room(void) {
    char path[80];
    snprintf(path, sizeof path, "%s_small.new", g_file);
    g_full = 1;
    g_buttons = 2;
    soft_begin(&HAL, hear);
    open_view();
    assert(run(60, W, 0) == 0 && g_state == BEGUN && !g_tiny && g_tells_none == 1 && access(path, F_OK) != 0);
    until_soft(W, 2);
    close_view();
}

/* One of the two is registered anew, or taken back, while the view is open: the other one still reaches the sink */
static void again(void) {
    open_view();
    until_soft(W, 2);
    assert(soft_register(&g_disp, 4, false, sink_back, &g_file, reg_pop) == 0);
    run(10, W, 2);
    soft_word("");                                              /* the word goes: what is registered stays as it is */
    assert(soft_register(&g_disp, 4, true, sink_seen, &g_file, reg_seen) == 0);
    run(10, W, 0);
    assert(soft_register(&g_disp, 4, true, NULL, &g_file, reg_seen) == 0 && !g_seen);
    for (int i = 1; i >= 0; i--) if (g_queue[i]) assert(g_popped(&g_disp, 4, g_queue[i], g_user) == 7);
    g_queue[0] = g_queue[1] = NULL;
    close_view();
}

/* The library forgets nothing when a plane changes hands, and it can show or return a picture between the two registrations of the
 * next sink: then one function is the last sink's, and `user` the new one's */
static void between(void) {
    uint8_t copy[DESC] __attribute__((aligned(16)));
    memcpy(copy, g_dji[0].desc, sizeof copy);
    put(copy, F_NUMBER, g_number);
    assert(g_seen(&g_disp, 4, copy, g_user) == 8);
    g_dji[0].with_display = 1;
    assert(g_popped(&g_disp, 4, g_dji[0].desc, g_user) == 7);
}

static void drones_after_ours(void) {
    open_view();
    until_soft(W, 2);
    close_view();
    g_sink = g_drones;                                          /* display.c leaves its registrations alone */
    reg_pop(&g_disp, 4, sink_back, g_drones);
    between();
    reg_seen(&g_disp, 4, sink_seen, g_drones);
    between();
}

static int other(void *d, int8_t p, void *frame, void *user) { (void)d; (void)p; (void)frame; (void)user; return 9; }
static void ours_after_drones(void) {
    reg_pop(&g_disp, 4, sink_back, g_drones);
    reg_seen(&g_disp, 4, sink_seen, g_drones);
    assert(soft_register(&g_disp, 4, false, sink_back, &g_file, reg_pop) == 0);
    between();
    assert(soft_register(&g_disp, 4, true, sink_seen, &g_file, reg_seen) == 0);
    between();
    until_soft(W, 2);
    close_view();
    /* functions of another sink of DJI's: not through ours, and never soft */
    assert(soft_register(&g_disp, 4, false, other, &g_file, reg_pop) == 0 && g_popped == other && g_user == &g_file);
    assert(soft_register(&g_disp, 4, true, sink_seen, &g_file, reg_seen) == 0);
    say_level(2, now_ms());
    assert(soft_instead(&g_disp, 4, g_dji[0].desc, W, 0, 0) == g_dji[0].desc);
}

/* That name is not known: sharp, and all else as ever */
static void no_device(void) {
    g_memory = "";
    open_view();
    assert(run(10, W, 2) == 0 && g_state == OFF);
    close_view();
}

static void no_memory(void) {
    g_no_memory = true;
    open_view();
    assert(run(10, W, 2) == 0 && g_state == OFF);
    close_view();
}

int main(int argc, char **argv) {
    static void (*const CASES[])(void) = { plain, softened, slow, refused, unit_refuses, hangs, closes_in_time, no_memory, buttons, hurries, ages, steps, steps_late, steps_just_late, steps_closed, steps_again, steps_refused, steps_no_memory, stays, some_stay, given_back, too_little, not_all, closed_meanwhile, kept, kept_after_a_refusal, none_goes, lays, no_fine, no_file, no_room, unheard, again, drones_after_ours, ours_after_drones, no_device, home_says };
    const int n = (int)(sizeof CASES / sizeof *CASES);
    if (argc == 2) {
        begin_all();
        CASES[atoi(argv[1])]();
        unlink(g_file);
        unlink(g_heap);
        may(false);
        fflush(NULL);
        _exit(0);
    }
    for (int i = 0; i < n; i++) {
        int st = 0;
        char arg[8];
        snprintf(arg, sizeof arg, "%d", i);
        const pid_t p = fork();
        if (!p) { execl(argv[0], argv[0], arg, (char *)NULL); _exit(127); }
        assert(waitpid(p, &st, 0) == p);
        if (st) { printf("case %d fails\n", i); return 1; }
    }
    puts("The room soft in time, DJI's own pictures back to DJI, and sharp whenever something is wrong.");
    return 0;
}
