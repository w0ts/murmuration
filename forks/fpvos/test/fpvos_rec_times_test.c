/*
 * fpvos_rec_times_test.c — rec_times.c and movtime.c, from the press to the corrected file, over a card that is a folder, a
 * clock of its own and a recorder as DJI's is described: it takes every second refresh of the panel, frames come late or
 * get lost, and each is put on a grid by its gap to the one before, at least one slot on. Named as an argument, a copy of
 * a real recording is read and corrected too.
 *
 * The layout of the MOV is that of two of DJI's (ftyp, mdat, then moov with one video track, version 0, 60000 ticks a s).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static int64_t g_ns = 5000000000000LL; /* CLOCK_MONOTONIC */
static long g_left = -1;               /* so many bytes can still be written, -1: all */
static int fake_clock(clockid_t c, struct timespec *t)
{
    const int64_t ns = g_ns + (c == CLOCK_REALTIME ? 1700000000LL * 1000000000 : 0);
    t->tv_sec = (time_t)(ns / 1000000000);
    t->tv_nsec = (long)(ns % 1000000000);
    return 0;
}
static ssize_t short_pwrite(int fd, const void *b, size_t n, off_t at)
{
    if (g_left < 0) return pwrite(fd, b, n, at);
    const size_t k = (long)n < g_left ? n : (size_t)g_left;
    g_left -= (long)k;
    return pwrite(fd, b, k, at) == (ssize_t)k && k == n ? (ssize_t)n : -1;
}
#define clock_gettime fake_clock
#define MOVTIME_PWRITE short_pwrite
#define REC_TIMES_NO_THREAD
#include "../preload/movtime.c"
#include "../preload/rec_times.c"
#undef clock_gettime
#undef NDEBUG
#include <assert.h>

#define REAL0 1700000000LL
#define US(s) ((int64_t)((s) * 1e9))

static char g_dir[64], g_log[1 << 16];
static int g_now = IDLE;
static int state(void) { return g_now; }
static void h_log(char level, const char *who, const char *fmt, ...)
{
    va_list a;
    const size_t n = strlen(g_log);
    (void)level; (void)who;
    va_start(a, fmt);
    vsnprintf(g_log + n, sizeof g_log - n, fmt, a);
    va_end(a);
}
static int said(const char *what) { const int r = strstr(g_log, what) != NULL; g_log[0] = 0; return r; }

/* ---- what the recorder does ---- */
static uint32_t g_seed = 1;
static double uni(void) { g_seed = g_seed * 1664525u + 1013904223u; return (g_seed >> 8) / 16777216.0; }
static double gauss(void) { double s = -6; for (int i = 0; i < 12; i++) s += uni(); return s; }

typedef struct { double hz, hz2, grid, jitter, loss, stall; } how_t; /* hz2: the panel's after half of it; stall: s with no frame */
#define MAX 40000
static struct { double at[MAX]; uint32_t slots[MAX], slot; int n; } M; /* when each frame was taken; how long it lasts, in slots; a slot's ticks */

static void record(const how_t *h, double s)
{
    double t = 0, was = 0;
    M.n = 0;
    M.slot = (uint32_t)(60000 / h->grid);
    while (t < s && M.n < MAX) {
        const int gone = h->stall > 0 && t > s / 3 && t < s / 3 + h->stall;
        if (!gone && uni() >= h->loss) {
            const double came = t + h->jitter * gauss();
            if (M.n) M.slots[M.n - 1] = (uint32_t)fmax(1, floor((came - was) * h->grid + 0.5));
            M.at[M.n] = t;
            M.slots[M.n++] = 1;
            was = came;
        }
        t += 2 / (h->hz2 > 0 && t > s / 2 ? h->hz2 : h->hz);
    }
}

static FILE *g_f;
static void w32(uint32_t v) { uint8_t b[4]; put32(b, v); fwrite(b, 1, 4, g_f); }
static void head(uint32_t n, const char *t) { w32(n); fwrite(t, 1, 4, g_f); }
static void nul(int n) { while (n-- > 0) fputc(0, g_f); }

/* Frames `from` to `to` of it as a file made at `made` (CLOCK_REALTIME, s) */
static void movie(const char *name, int from, int to, double made, int tracks, const char *kind)
{
    static uint32_t e[MAX][2];
    const uint32_t scale = 60000, one = M.slot;
    uint32_t n = 0, ticks = 0, frames = (uint32_t)(to - from);
    char p[160];
    for (int i = from; i < to; i++) {
        if (!n || e[n - 1][1] != M.slots[i] * one) { e[n][0] = 0; e[n++][1] = M.slots[i] * one; }
        e[n - 1][0]++;
        ticks += M.slots[i] * one;
    }
    const uint32_t stts = 16 + 8 * n, stbl = 8 + stts + 20, minf = 8 + stbl, mdia = 8 + 32 + 45 + minf, trak = 8 + 92 + 36 + 20 + mdia;
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    assert((g_f = fopen(p, "wb")));
    head(20, "ftyp"); fwrite("qt  ", 1, 4, g_f); w32(512); fwrite("qt  ", 1, 4, g_f);
    head(8, "wide");
    head(1008, "mdat"); for (int i = 0; i < 1000; i++) fputc(i & 255, g_f);
    head(8 + 108 + trak * (uint32_t)tracks + 72, "moov");
    head(108, "mvhd"); w32(0); w32((uint32_t)((int64_t)made + MAC_EPOCH)); w32(0); w32(scale); w32(ticks); nul(80);
    for (int t = 0; t < tracks; t++) {
        head(trak, "trak");
        head(92, "tkhd"); w32(3); nul(8); w32(1); w32(0); w32(ticks); nul(60);
        head(36, "edts"); head(28, "elst"); w32(0); w32(1); w32(ticks); w32(0); w32(0x10000);
        head(20, "tref"); nul(12);
        head(mdia, "mdia");
        head(32, "mdhd"); w32(0); w32(0); w32(0); w32(scale); w32(ticks); w32(0);
        head(45, "hdlr"); w32(0); w32(0); fwrite(kind, 1, 4, g_f); nul(25);
        head(minf, "minf"); head(stbl, "stbl");
        head(stts, "stts"); w32(0); w32(n);
        for (uint32_t i = 0; i < n; i++) { w32(e[i][0]); w32(e[i][1]); }
        head(20, "stsz"); w32(0); w32(1000); w32(frames);
    }
    head(72, "udta"); nul(64);
    fclose(g_f);
}

/* ---- what a file says ---- */
static double g_time[MAX + 1]; /* when each frame is shown */
static int times(const char *name, movtime_t *is)
{
    mov_t m;
    uint8_t b[8];
    int n = 0;
    uint64_t t = 0;
    const int fd = open_movie(name, O_RDONLY);
    assert(fd >= 0 && parse(fd, &m) == 0);
    for (uint32_t i = 0; i < m.entries; i++) {
        assert(rd(fd, m.stts + 8 + 8ull * i, b, 8) == 0);
        for (uint32_t k = be32(b); k; k--) { assert(n < MAX && be32(b + 4) > 0); g_time[n++] = (double)t / m.scale; t += be32(b + 4); }
    }
    g_time[n] = (double)t / m.scale;
    close(fd);
    if (is) *is = m.is;
    return n;
}
static double secs(const char *name) { return g_time[times(name, NULL)]; }

/* All durations say the same as the frames' */
static void agree(const char *name)
{
    mov_t m;
    uint8_t b[4];
    const int fd = open_movie(name, O_RDONLY);
    assert(parse(fd, &m) == 0);
    const uint64_t at[4] = { m.mdhd + 16, m.tkhd + 20, m.elst + 8, m.mvhd + 16 };
    for (int i = 0; i < 4; i++) assert(rd(fd, at[i], b, 4) == 0 && fabs((double)be32(b) / 60000 - m.is.seconds) < 1e-4);
    close(fd);
}

static uint32_t sum(const char *name)
{
    char p[160];
    uint32_t h = 2166136261u;
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    FILE *f = fopen(p, "rb");
    assert(f);
    for (int c; (c = fgetc(f)) != EOF;) h = (h ^ (uint32_t)c) * 16777619u;
    fclose(f);
    return h;
}

/* ---- a session ---- */
static void pass(double s, int st)
{
    g_now = st;
    for (int i = 0; i < (int)(s * 4 + 0.5); i++) { (void)round_step(); g_ns += 250000000; }
}
static double real(void) { return (double)g_ns * 1e-9 + REAL0; }

/* From the press on: 0.7 s to the first frame, `s` of frames, the press again, half a second to close the file(s) */
static void take(const how_t *h, double s, const char *a, const char *b)
{
    rec_times_began(g_ns);
    pass(0.75, STARTING);
    const double made = real();
    record(h, s);
    pass(s, RECORDING);
    rec_times_stopped();
    pass(0.5, STOPPING);
    movie(a, 0, b ? M.n / 3 : M.n, made, 1, "vide");
    if (b) movie(b, M.n / 3, M.n, made + M.at[M.n / 3], 1, "vide");
}

static void test_modes(void)
{
    static const double panel[] = { 100.08, 89.997 }, grid[] = { 48, 50, 60 };
    static const struct { double jitter, loss; const char *what; } bad[] = {
        { 0.001, 0, "steady" }, { 0.0035, 0, "jitter" }, { 0.006, 0.1, "jitter, 10 % lost" }, { 0.005, 0.2, "jitter, 20 % lost" },
    };
    int k = 200;
    printf("  panel  grid                         DJI's    ours   off its place by\n");
    for (int p = 0; p < 2; p++) for (int g = 0; g < 3; g++) for (int b = 0; b < 4; b++) {
        const how_t h = { .hz = panel[p], .grid = grid[g], .jitter = bad[b].jitter, .loss = bad[b].loss };
        char name[32];
        movtime_t is;
        snprintf(name, sizeof name, "101MEDIA/DJI_%04d.MOV", k++);
        take(&h, 180, name, NULL);
        const double was = secs(name);
        const uint32_t n = (uint32_t)M.n;
        pass(2, IDLE);
        times(name, &is);
        agree(name);
        double off = 0, least = 1, most = 0;
        for (int i = 0; i < M.n; i++) {
            const double d = g_time[i + 1] - g_time[i];
            off = fmax(off, fabs(g_time[i] - (M.at[i] - M.at[0])));
            if (d < 0.05) { least = fmin(least, d); most = fmax(most, d); } /* but where some are missing */
        }
        printf("  %5.1f    %2.0f  %-20s %+6.1f %%  %+5.2f %%  %4.0f ms\n", panel[p], grid[g], bad[b].what, (was / 180 - 1) * 100, (is.seconds / 180 - 1) * 100, off * 1e3);
        assert(is.frames == n && fabs(is.seconds - 180) < 0.9);         /* half a percent */
        assert(off < 1.5 && most < 1.3 * least);
        assert(Q.n == 0 && said("ms a frame"));
    }
}

static void test_length(void) /* the rule by itself */
{
    double k;
    /* OpenOFDM's recordings of 19 December with DJI's clock in the picture: the press, the press, made in second, frames, holes, lasted */
    static const struct { double start, stop, made; uint32_t frames; double hole, lasted; } was[] = {
        { 17.658, 41.074, 19, 889, 2.68, 21.87 }, { 48.984, 113.111, 50, 3091, 0.80, 63.29 },
        { 45.696, 128.559, 46, 3935, 1.48, 82.46 }, { 40.731, 211.029, 41, 8243, 2.16, 169.48 },
    };
    for (int i = 0; i < 4; i++) {
        const uint32_t holes = (uint32_t)(was[i].hole / 0.1);           /* how many is not told: some */
        const double wall = was[i].stop - fmax(was[i].made + 0.2, was[i].start), hole_s = was[i].hole + holes * 0.02;
        const double p = rec_times_period(wall, was[i].frames, holes, hole_s, &k), is = p * (was[i].frames - holes) + k * hole_s;
        assert(p > 0 && fabs(is / was[i].lasted - 1) < 0.015);
    }
    assert(rec_times_period(100, 4900, 0, 0, &k) > 0.0204 && k == 1);
    assert(rec_times_period(99.7, 5000, 0, 0, &k) == TG_RECORD_SLOT_US * 1e-6);  /* the start is not known that well */
    assert(rec_times_period(97, 5000, 0, 0, &k) == 0);                  /* too many for the time: not only ours */
    assert(rec_times_period(300, 5000, 0, 0, &k) == 0);                 /* too few */
    assert(rec_times_period(5, 250, 0, 0, &k) == 0);
    assert(rec_times_period(-1, 5000, 0, 0, &k) == 0 && rec_times_period(5, 5000, 5000, 400, &k) == 0);
    const double p = rec_times_period(100, 4900, 40, 4, &k);            /* DJI's gaps are too long to fit */
    assert(p == TG_RECORD_SLOT_US * 1e-6 && k > 0.5 && k < 1 && fabs(4860 * p + 4 * k - 100) < 1e-6);
}

static void test_card(void)
{
    const how_t h = { .hz = 100.08, .grid = 50, .jitter = 0.005, .loss = 0.05 };
    const char *a = "101MEDIA/DJI_0301.MOV", *b = "101MEDIA/DJI_0302.MOV", *c = "101MEDIA/DJI_0303.MOV", *d = "101MEDIA/DJI_0304.MOV";

    /* a pause of 3 s in the frames (a slow card) stays where it is */
    const how_t stall = { .hz = 100.08, .grid = 50, .jitter = 0.005, .loss = 0.05, .stall = 3 };
    take(&stall, 60, a, NULL);
    pass(2, IDLE);
    times(a, NULL);
    for (int i = 0; i < M.n; i++) assert(fabs(g_time[i] - (M.at[i] - M.at[0])) < 1);
    assert(fabs(g_time[M.n] - 60) < 0.6);

    /* nothing is touched before DJI is done, nor what was there */
    const uint32_t old = sum(a);
    take(&h, 60, b, NULL);
    const uint32_t raw = sum(b);
    pass(1, IDLE);
    assert(sum(b) == raw);
    pass(0.5, IDLE);
    assert(sum(b) != raw && sum(a) == old && fabs(secs(b) - 60) < 0.6);

    /* in two files */
    take(&h, 90, c, d);
    pass(2, IDLE);
    assert(fabs(secs(c) - 30) < 0.8 && fabs(secs(d) - 60) < 0.8 && fabs(secs(c) + secs(d) - 90) < 0.6);

    /* the link is lost and comes back: the next one runs before the first got its times, and both do */
    const char *e = "101MEDIA/DJI_0305.MOV", *f = "101MEDIA/DJI_0306.MOV";
    take(&h, 30, e, NULL);
    pass(0.25, IDLE);
    const uint32_t first = sum(e);
    take(&h, 45, f, NULL);
    assert(sum(e) == first && Q.n == 2);                                /* the card is DJI's while it records */
    pass(2.5, IDLE);
    assert(fabs(secs(e) - 30) < 0.6 && fabs(secs(f) - 45) < 0.6 && Q.n == 0);

    /* the card is full: DJI ends it, nobody pressed */
    const char *g = "102MEDIA/DJI_0307.MOV";                            /* and in the next folder */
    rec_times_began(g_ns);
    pass(0.75, STARTING);
    const double made = real();
    record(&h, 40);
    pass(40, RECORDING);
    movie(g, 0, M.n, made, 1, "vide");
    pass(2, IDLE);
    assert(fabs(secs(g) - 40) < 0.9 && Q.n == 0);

    /* the panel changes its rate on the way: as long as it was, and the part before it off by less than it differs */
    const char *i = "102MEDIA/DJI_0308.MOV";
    const how_t two = { .hz = 100.08, .hz2 = 89.997, .grid = 50, .jitter = 0.005 };
    take(&two, 120, i, NULL);
    pass(2, IDLE);
    times(i, NULL);
    double off = 0;
    for (int k = 0; k < M.n; k++) off = fmax(off, fabs(g_time[k] - (M.at[k] - M.at[0])));
    printf("  100 to 90 Hz after 60 of 120 s: %.2f s long, a frame at most %.1f s off\n", g_time[M.n], off);
    assert(fabs(g_time[M.n] - 120) < 0.6 && off < 4);
    g_log[0] = 0;
}

static void test_not_ours(void)
{
    const how_t h = { .hz = 100.08, .grid = 50, .jitter = 0.005, .loss = 0.05 };
    char p[160];

    /* another file lies between ours by its number, but was made at another time: all are left alone */
    const char *a = "102MEDIA/DJI_0401.MOV", *b = "102MEDIA/DJI_0402.MOV";
    take(&h, 30, a, NULL);
    movie(b, 0, M.n, real() - 4000, 1, "vide");
    uint32_t sa = sum(a), sb = sum(b);
    pass(3, IDLE);
    assert(sum(a) == sa && sum(b) == sb && Q.n == 0 && said("not made meanwhile"));

    /* what DJI records after us: not ours, and the clock says so */
    const char *c = "102MEDIA/DJI_0403.MOV", *d = "102MEDIA/DJI_0404.MOV";
    take(&h, 30, c, NULL);
    pass(0.5, IDLE);
    pass(10, RECORDING);
    movie(d, 0, 501, real() - 9, 1, "vide");
    sb = sum(d);
    pass(3, IDLE);
    assert(sum(d) == sb && Q.n == 0);

    /* two tracks, or sound: not DJI's layout. It is waited for, for 20 s, and nothing is written */
    static const struct { const char *name; int tracks; const char *kind; } odd[] = {
        { "102MEDIA/DJI_0405.MOV", 2, "vide" }, { "102MEDIA/DJI_0406.MOV", 1, "soun" } };
    for (int i = 0; i < 2; i++) {
        take(&h, 30, odd[i].name, NULL);
        movie(odd[i].name, 0, M.n, real() - 30, odd[i].tracks, odd[i].kind);
        sa = sum(odd[i].name);
        pass(19, IDLE);
        assert(Q.n == 1);
        pass(3, IDLE);
        assert(sum(odd[i].name) == sa && Q.n == 0 && said("no finished file"));
        snprintf(p, sizeof p, "%s/%s", g_dir, odd[i].name);
        assert(unlink(p) == 0);
    }

    /* cut off anywhere, as by a flat battery: never written to */
    const char *t = "102MEDIA/DJI_0407.MOV";
    snprintf(p, sizeof p, "%s/%s", g_dir, t);
    record(&h, 20);
    movie(t, 0, M.n, real(), 1, "vide");
    struct stat st;
    assert(stat(p, &st) == 0);
    for (off_t cut = st.st_size - 73; cut >= 0; cut = cut > 2000 ? cut - 397 : cut - 1) {
        movtime_t m;
        assert(truncate(p, cut) == 0);
        sa = sum(t);
        const int fd = open_movie(t, O_RDWR);
        assert(movtime_read(fd, &m) == -1 && movtime_retime(fd, 0.02, 1, NULL) == -1);
        close(fd);
        assert(sum(t) == sa);
    }
    take(&h, 20, "102MEDIA/DJI_0408.MOV", NULL);                        /* one that is torn does not keep the next from it */
    pass(2, IDLE);
    assert(fabs(secs("102MEDIA/DJI_0408.MOV") - 20) < 0.6);

    /* stays too short to tell; a start that never came to anything; no card */
    const char *s = "102MEDIA/DJI_0409.MOV";
    take(&h, 5, s, NULL);
    sa = sum(s);
    pass(2, IDLE);
    assert(sum(s) == sa && Q.n == 0 && said("left as they are"));
    rec_times_began(g_ns);
    pass(21, IDLE);
    assert(Q.n == 0);
    g_dcim = "/nonexistent";
    rec_times_began(g_ns);
    pass(1, RECORDING);
    rec_times_stopped();
    pass(22, IDLE);
    assert(Q.n == 0 && said("no finished file"));
    g_dcim = g_dir;

    /* more of them than there is room for */
    for (int i = 0; i < PENDING + 2; i++) { rec_times_began(g_ns); rec_times_stopped(); }
    assert(Q.n == PENDING && said("too many at once"));
    pass(200, IDLE);
    assert(Q.n == 0);
}

/* The write ends after any number of bytes, as when the goggles are switched off just then: the file is complete and plays */
static void test_cut_write(void)
{
    const how_t h = { .hz = 100.08, .grid = 50, .jitter = 0.005, .loss = 0.05 };
    const char *a = "102MEDIA/DJI_0501.MOV";
    movtime_t was, is;
    record(&h, 20);
    movie(a, 0, M.n, real(), 1, "vide");
    const uint32_t before = sum(a);
    int fd = open_movie(a, O_RDWR);
    mov_t m;
    assert(parse(fd, &m) == 0);
    was = m.is;
    const long all = 8L * m.entries + 16;
    for (long cut = 0; cut <= all; cut += cut < 40 || cut > all - 40 ? 1 : 13) {
        g_left = cut;
        assert(movtime_retime(fd, 0.021, 1, NULL) == (cut < all ? -3 : 0));
        g_left = -1;
        assert(times(a, &is) == (int)was.frames);                       /* no gap is nothing, and none is absurd */
        for (uint32_t i = 0; i < is.frames; i++) assert(g_time[i + 1] - g_time[i] < 0.3);
        close(fd);
        movie(a, 0, M.n, real(), 1, "vide");
        fd = open_movie(a, O_RDWR);
    }
    close(fd);
    assert(sum(a) == before);
    fd = open_movie(a, O_RDONLY);                                       /* a card that is locked */
    assert(movtime_retime(fd, 0.021, 1, NULL) == -3 && sum(a) == before);
    close(fd);
}

int main(int argc, char **argv)
{
    static const tg_host host = { .log = h_log, .mod_id = "fpvos" };
    char p[160];
    rec_times_began(1); /* before the start: nothing */
    assert(Q.n == 0);
    strcpy(g_dir, "/tmp/fpvos-rec-XXXXXX");
    assert(mkdtemp(g_dir));
    g_dcim = g_dir;
    for (int i = 101; i < 103; i++) { snprintf(p, sizeof p, "%s/%dMEDIA", g_dir, i); assert(mkdir(p, 0700) == 0); }
    rec_times_start(&host, state);
    record(&(how_t){ .hz = 100, .grid = 50 }, 20);
    movie("101MEDIA/DJI_0100.MOV", 0, M.n, real() - 100, 1, "vide");
    const uint32_t old = sum("101MEDIA/DJI_0100.MOV");
    test_length();
    test_modes();
    test_card();
    test_not_ours();
    test_cut_write();
    assert(sum("101MEDIA/DJI_0100.MOV") == old);
    if (argc > 1) {
        movtime_t was, is;
        const int fd = open(argv[1], O_RDWR);
        assert(fd >= 0 && movtime_read(fd, &was) == 0);
        const double s = argc > 2 ? atof(argv[2]) : (was.seconds - was.hole_s) / (was.frames - was.holes);
        const int r = movtime_retime(fd, s, 1, &is);
        printf("%s: %u frames, %.3f s, a grid of %.3f ms, %u gaps of %.3f s; %d: now %.3f s\n", argv[1], was.frames, was.seconds, was.grid * 1e3, was.holes, was.hole_s, r, r ? 0 : is.seconds);
        close(fd);
    }
    snprintf(p, sizeof p, "rm -r '%s'", g_dir);
    assert(system(p) == 0);
    printf("fpvos_rec_times_test: ok\n");
    return 0;
}
