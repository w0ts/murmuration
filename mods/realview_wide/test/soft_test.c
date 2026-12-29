/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* soft.c with a made-up display and 2D unit. One case per process: ./soft_test N, without N all of them. */
#include <assert.h>
#include <stdarg.h>
#include <sys/stat.h>
#include <sys/wait.h>
#define HANGS 3000
#define LEAVE 800
#include "../soft.c"

enum { DJIS = 5 };
static struct { uint8_t desc[DESC] __attribute__((aligned(16))); uint8_t *px; int with_display, back; } g_dji[DJIS];
static _Atomic int g_slow_ms, g_refuse, g_slow_now;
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
static int mem_get(void *d, void **m, uint32_t n, uint32_t a, uint32_t b, uint32_t c) { (void)d; (void)a; (void)b; (void)c; if (g_no_memory) return -1; *m = calloc(1, n); return 0; }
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
    if (g_slow_ms >= 2000 && which(f) >= 0) g_slow_now = 1;
    usleep((useconds_t)g_slow_ms * 1000);
    for (int i = 0; i < DJIS; i++) assert(t != g_dji[i].desc);
    const int fw = (int)get(f, F_W), fh = (int)get(f, F_H), fs = (int)get(f, F_STRIDE), tw = (int)get(t, F_W), th = (int)get(t, F_H), ts = (int)get(t, F_STRIDE);
    scale(pixels(f), fw, fh, fs, pixels(t), tw, th, ts, 1);
    for (int c = 0; c < 2; c++) scale(pixels(f) + get(f, F_UV_OFF) + c, fw / 2, fh / 2, fs, pixels(t) + get(t, F_UV_OFF) + c, tw / 2, th / 2, ts, 2);
    return 0;
}

static const struct soft_hal HAL = { dev_open, dev_start, mem_get, mem_show, make, unit };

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

static void close_view(void) {
    soft_leave(&g_disp, 4);
    for (int i = 1; i >= 0; i--) if (g_queue[i]) g_popped(&g_disp, 4, g_queue[i], g_user);
    g_queue[0] = g_queue[1] = NULL;
    soft_gone(&g_disp, 4);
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
static int g_tells_soft, g_tells_sharp;
static void hear(const char *fmt, ...) {
    g_tells_soft += strstr(fmt, "soft behind Home's buttons") != NULL;
    g_tells_sharp += strstr(fmt, "came in while the view was open") != NULL;
}

static void buttons(void) {
    char path[80];
    struct tiny t = { 0 };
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
    assert(t.luma[SH / 2][0] < t.luma[SH / 2][SW / 2] && t.luma[SH / 2][SW / 2] < t.luma[SH / 2][SW - 1] && t.luma[SH / 2][SW - 1] < 105 && t.uv[3][5] == 128);
    assert(g_tells_soft == 1 && !g_tells_sharp);
    until_soft(1392, 2);                                        /* the whole room after that */
    close_view();
    unlink(path);
}

/* As far as Home says: from nearly the cells alone to very soft */
static void home_says(void) {
    static const struct { int level, px, want; } SAID[] = { { 1, 0, 25 }, { 3, 0, 60 }, { 1, 10, 10 }, { 2, 32, 32 }, { 1, 1, 10 }, { 3, 9999, 320 }, { 3, -5, 60 }, { 0, 25, 0 } };
    int buttons, before = 1000;
    bool over;
    for (size_t i = 0; i < sizeof SAID / sizeof *SAID; i++) {
        g_buttons = SAID[i].level;
        g_px = SAID[i].px;
        say_level(0, now_ms());
        assert(wanted(now_ms(), &buttons, &over) == 0 && buttons == SAID[i].want && over == (g_px != 0));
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
    static void (*const CASES[])(void) = { plain, softened, slow, refused, unit_refuses, hangs, closes_in_time, no_memory, buttons, no_file, unheard, again, drones_after_ours, ours_after_drones, no_device, home_says };
    const int n = (int)(sizeof CASES / sizeof *CASES);
    if (argc == 2) {
        begin_all();
        CASES[atoi(argv[1])]();
        unlink(g_file);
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
