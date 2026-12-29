/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* panel_blur.h: what the home screen may ask for, where the softened rows go, and that it gives way. With "time" as an argument
 * also how long it takes here; with "still IN OUT LEVEL" the panel's part of an NV12 picture of 1920x1080 is softened */
/* The rules are tested, not this computer's speed: so much time that it is never too slow. Its own thread is made slow by the clock that
 * it reads around its work */
#define PB_DRAW_US 1000000
#include <time.h>
#include <unistd.h>
static unsigned slow_us;
static int slow_clock(clockid_t c, struct timespec *t) {
    if (c == CLOCK_THREAD_CPUTIME_ID) usleep(__atomic_load_n(&slow_us, __ATOMIC_RELAXED));
    return clock_gettime(c, t);
}
#define clock_gettime slow_clock
#include "../view/panel_blur.h"
#undef clock_gettime

static int failed;
#define CHECK(c) do { if (!(c)) { printf("%s:%d: %s\n", __FILE__, __LINE__, #c); failed = 1; } } while (0)

static int bad, lines;
static char last[800];
static int weak(void) { return __atomic_load_n(&bad, __ATOMIC_RELAXED); }
static int told_soft, told_plain, told_late;
static void say(const char *t) {
    lines++;
    told_soft |= strstr(t, "pictures softened") != NULL;
    told_late += strstr(t, "until the panel is closed") != NULL;
    told_plain |= strstr(t, "pictures plain") != NULL;
    snprintf(last, sizeof last, "%s", t);
}

static int64_t now_ms(void) { return (int64_t)(pb_us() / 1000u); }
static void ask_once(const char *path, const char *what, int64_t at) {
    char tmp[220];
    snprintf(tmp, sizeof tmp, "%s.new", path);
    FILE *f = fopen(tmp, "w");
    fprintf(f, "%sat=%lld\n", what, (long long)at);
    fclose(f);
    rename(tmp, path);
}

/* As the home screen does, again and again (picture()), until it closes its panel or hangs */
static const char *home_path, *home_what;
static int64_t home_at;
static void ask(const char *path, const char *what, int64_t at) {
    home_path = path; home_what = what; home_at = at;
    ask_once(path, what, at);
}
static void home(void) {
    if (home_path && now_ms() - home_at > 300) ask(home_path, home_what, now_ms());
}
static void hangs(void) { home_path = NULL; }
static void closes(const char *path) { hangs(); unlink(path); }

#define GOOD "level=2\nx=34\ny=34\nw=1800\nh=1012\nr=28\n"

static void requests(void) {
    pb_ask_t a;
    CHECK(pb_ask_read(GOOD "at=1000\n", 1400, &a) && a.level == 2 && a.w == 1800 && a.r == 28);
    CHECK(!pb_ask_read(GOOD "at=1000\n", 1000 + PB_OLD_MS + 1, &a));         /* its writer hangs or is gone */
    CHECK(!pb_ask_read(GOOD "at=2000\n", 1000, &a));
    CHECK(!pb_ask_read(GOOD, 1000, &a));                                     /* not whole */
    CHECK(!pb_ask_read(GOOD "at=1000", 1000, &a));
    CHECK(!pb_ask_read("", 1000, &a));
    CHECK(a.px == 0 && pb_far(&a) == 320);
    CHECK(pb_ask_read(GOOD "px=25\nat=1000\n", 1400, &a) && a.level == 2 && pb_far(&a) == 25);
    CHECK(pb_ask_read(GOOD "px=1\nat=1000\n", 1400, &a) && pb_far(&a) == PB_LEAST);
    static const char *const NONSENSE[] = { GOOD "px=601\nat=1000\n", GOOD "px=-3\nat=1000\n", GOOD "px=x\nat=1000\n" };
    for (int i = 0; i < 3; i++) CHECK(pb_ask_read(NONSENSE[i], 1400, &a) && pb_far(&a) == 320);
    CHECK(!pb_ask_read("level=4\nx=0\ny=0\nw=400\nh=400\nr=0\nat=1\n", 1, &a));
    CHECK(!pb_ask_read("level=1\nx=1600\ny=0\nw=400\nh=400\nr=0\nat=1\n", 1, &a));
    CHECK(!pb_ask_read("level=1\nx=0\ny=900\nw=400\nh=400\nr=0\nat=1\n", 1, &a));
    CHECK(!pb_ask_read("level=1\nx=-4\ny=0\nw=400\nh=400\nr=0\nat=1\n", 1, &a));
    CHECK(!pb_ask_read("level=1\nx=0\ny=0\nw=70\nh=400\nr=40\nat=1\n", 1, &a));
    CHECK(!pb_ask_read("level=1x\nx=0\ny=0\nw=400\nh=400\nr=0\nat=1\n", 1, &a));
}

static uint8_t Y[1088 * 1920], C[544 * 1920];
static pb_small_t in;
static pb_soft_t out;

/* A plain picture stays what it is, and nothing outside the panel is touched, corners included */
static void lies(int w, int h, int cols, int rows) {
    const pb_ask_t a = { 3, 34, 34, 1800, 1012, 28, 0, 0 };
    in.cols = cols; in.rows = rows; in.w = w; in.h = h; in.born = 1;
    memset(in.p[0], 90, sizeof in.p[0]); memset(in.p[1], 40, sizeof in.p[1]); memset(in.p[2], 200, sizeof in.p[2]);
    CHECK(pb_make(&in, &a, &out));
    memset(Y, 7, sizeof Y); memset(C, 9, sizeof C);
    for (int r = 0; r < h; r += 12) pb_lay(&out, Y, C, 1920, r, r + 12 < h ? r + 12 : h);
    const int dx = (1920 - w) / 2, dy = (1080 - h) / 2;
    int wrong = 0, in_corner = 0;
    for (int y = 0; y < h; y++) for (int x = 0; x < 1920; x++) {
        const int px = x + dx - 34, py = y + dy - 34, inside = x < w && px >= 2 && py >= 2 && px < 1798 && py < 1010;
        const int ex = px < 28 ? 28 - px : px >= 1772 ? px - 1771 : 0, ey = py < 28 ? 28 - py : py >= 984 ? py - 983 : 0;
        const double far = sqrt((double)ex * ex + (double)ey * ey);
        const int v = Y[y * 1920 + x], c = C[y / 2 * 1920 + x], soft = v == 90 && c == (x & 1 ? 200 : 40), plain = v == 7;
        if (!inside && (px < -1 || py < -1 || px > 1801 || py > 1013 || x >= w)) wrong += !plain;
        else if (inside && (!ex || !ey)) wrong += !soft;
        else if (inside && w == 1920 && far > 32) { wrong += !plain; in_corner++; }
    }
    CHECK(!wrong);
    CHECK(w != 1920 || in_corner > 0);
}

/* A bright right half and its mirrors beyond both edges, softened by the book */
static double half_soft(double x, double sigma) {
    double v = 0;
    for (int k = -2; k <= 2; k++) v += erf((x - 960 - 3840 * k) / sigma / sqrt(2)) - erf((x - 2880 - 3840 * k) / sigma / sqrt(2));
    return 120 * v;
}

/* Each step of Home's slider (its behind.rs) is softer than the one before, and as wide as it says */
static void steps(void) {
    static const int STEP[] = { 12, 25, 50, 100, 180, 250, 320, 410, 500, 600 };
    in.cols = 240; in.rows = 135; in.w = 1920; in.h = 1080;
    for (int r = 0; r < 135; r++) for (int c = 0; c < 240; c++) in.p[0][r][c] = c < 120 ? 0 : 240;
    int before = 1000;
    for (int i = 0; i < 10; i++) {
        const pb_ask_t a = { 1, 0, 0, 1920, 1080, 0, 0, STEP[i] };
        CHECK(pb_make(&in, &a, &out));
        const uint8_t *mid = out.luma[pb_cells(out.span) / 2];
        const int beside = mid[960 + STEP[i] / 2] - mid[960 - STEP[i] / 2], step = mid[990] - mid[929];
        if (getenv("SHOW")) printf("%d px: %d within one of them, %d in the middle\n", STEP[i], beside, step);
        CHECK(step < before && beside > 70 && beside < 105);      /* half a sigma each way: 38 % of 240 */
        before = step;
    }
}

static void softens(void) {
    in.cols = 120; in.rows = 90; in.w = 1920; in.h = 1080;
    for (int r = 0; r < 90; r++) for (int c = 0; c < 120; c++) in.p[0][r][c] = c < 60 ? 0 : 240;
    int before = 1000;
    for (int level = 1; level <= 3; level++) {
        const pb_ask_t a = { level, 0, 0, 1920, 1080, 0, 0, 0 };
        CHECK(pb_make(&in, &a, &out));
        int step = 0, falls = 0;
        const uint8_t *mid = out.luma[pb_cells(out.span) / 2];
        for (int x = 1; x < 1920; x++) {
            const int d = mid[x] - mid[x - 1];
            if (d > step) step = d;
            falls += d < 0;
        }
        CHECK(step <= before && step <= 3 && !falls);         /* the more the softer, without rings */
        double off = 0;                                       /* as wide as it says */
        for (int x = 0; x < 1920; x++) off = fmax(off, fabs(mid[x] - half_soft(x + 0.5, PB_SIGMA[level])));
        if (getenv("SHOW")) printf("level %d: at most %.1f of 240 off\n", level, off);
        CHECK(off <= 8);
        before = step;
    }
}

/* A room: dark, with a lamp, a window at the very edge and stripes of 8 cells, moved by x pixels */
static void room(int x, int cols, int rows) {
    in.cols = cols; in.rows = rows; in.w = 1920; in.h = 1080;
    for (int r = 0; r < rows; r++) for (int c = 0; c < cols; c++) {
        const int px = (c * 1920 + 960) / cols + x, py = (r * 1080 + 540) / rows;
        const int v = px > 1700 && py < 500 ? 250 : (px - 600) * (px - 600) + (py - 400) * (py - 400) < 3600 ? 255 : (px / 64 + py / 200) & 1 ? 60 : 20;
        in.p[0][r][c] = (uint8_t)v; in.p[1][r][c] = (uint8_t)(v / 2); in.p[2][r][c] = 128;
    }
}

/* The picture moves by a cell: no place jumps by more than what lies there may bring, and there is no step between the cells */
static void moves(int cols, int rows) {
    static uint8_t was[PB_ROWS][PB_W];
    for (int level = 1; level <= 3; level++) {
        const pb_ask_t a = { level, 0, 0, 1920, 1080, 0, 0, 0 };
        int jump = 0, side = 0, down_ = 0, kink = 0;
        for (int n = 0; n < 12; n++) {
            room(n * (1920 / cols), cols, rows);
            CHECK(pb_make(&in, &a, &out));
            for (int r = 0; r < pb_cells(out.span); r++) for (int x = 0; x < 1920; x++) {
                const int d = abs(out.luma[r][x] - was[r][x]);
                if (n && d > jump) jump = d;
            }
            memcpy(was, out.luma, sizeof was);
            memset(Y, 0, sizeof Y);
            pb_lay(&out, Y, C, 1920, 0, 1080);
            for (int y = 1; y < 1079; y++) for (int x = 1; x < 1919; x++) {
                const int v = Y[y * 1920 + x], r = Y[y * 1920 + x + 1], l = Y[y * 1920 + x - 1], b = Y[(y + 1) * 1920 + x], t = Y[(y - 1) * 1920 + x];
                if (abs(r - v) > side) side = abs(r - v);
                if (abs(b - v) > down_) down_ = abs(b - v);
                if (abs(r + l - 2 * v) > kink) kink = abs(r + l - 2 * v);
                if (abs(b + t - 2 * v) > kink) kink = abs(b + t - 2 * v);
            }
        }
        if (getenv("SHOW")) printf("%dx%d level %d: a cell further %d, beside %d, below %d, bend %d\n", cols, rows, level, jump, side, down_, kink);
        CHECK(jump <= 235 * (1920 / cols) * 2 / (5 * PB_SIGMA[level]) + 3);     /* what an edge of 235 brings there */
        CHECK(side <= 3 && down_ <= 3 && kink <= 3);
    }
}

/* What is bright outside the picture's own area does not exist, and what is at its edge stays there: a mirror, no stripe */
static void edge(void) {
    const pb_ask_t a = { 3, 34, 34, 1800, 1012, 28, 0, 0 };
    in.cols = 160; in.rows = 72; in.w = 1440; in.h = 1080;
    memset(in.p[0], 255, sizeof in.p[0]);
    for (int r = 0; r < 72; r++) memset(in.p[0][r], r < 71 ? 100 : 101, 160);
    CHECK(pb_make(&in, &a, &out));
    for (int x = 0; x < out.w; x++) CHECK(out.luma[pb_cells(out.span) / 2][x] == 100);
}

static uint8_t field_y[288][640], field_c[2][288][320];

static uint32_t lateness;
/* A picture as the viewers draw it; how many of its panel's middle came out softened */
static int picture(uint32_t us) {
    home();
    memset(Y, 5, sizeof Y);
    const int panel = pb_begin(1920, 1080);
    if (panel) {
        for (int r = 0; r < 1080; r += 12) pb_rows(Y, C, 1920, r, r + 12);
        pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080);
        pb_end(1, us, lateness);
    }
    return panel ? Y[540 * 1920 + 900] : -1;
}

static int pictures(int n, int want) {
    int seen = 0;
    for (int i = 0; i < n; i++) { seen += picture(1000) == want; usleep(4000); }
    return seen;
}

/* As long as it takes on a busy computer. `is`: softened (77) or not begun (-1) */
static void until(int is) { for (int i = 0; i < 3000 && picture(1000) != is; i++) usleep(4000); }

static int late_pictures(int n, uint32_t late) {
    int seen = 0;
    lateness = late;
    for (int i = 0; i < n; i++) { seen += picture(1000) == 77; usleep(4000); }
    lateness = 0;
    return seen;
}
static int tired(void) { return __atomic_load_n(&PB.tired, __ATOMIC_RELAXED); }

/* The picture changes, and our thread needs `slow` us for one: what lies there is old, but there, whole and of one picture */
static void behind(const char *path, unsigned slow, int late_enough) {
    ask(path, GOOD, now_ms());
    until(77);
    __atomic_store_n(&slow_us, slow, __ATOMIC_RELAXED);
    int other = 0, plain = 0, torn = 0, news = 0, was = -1, copied = 0;
    int i = 0;
    for (; i < 300 || (news <= 10 && i < 5000); i++) {
        memset(field_y, 60 + i % 100, sizeof field_y);
        picture(1000);
        copied += PB.copies;
        const int is = Y[540 * 1920 + 900];
        plain += is == 5;
        for (int r = 40; r < 1040; r++) torn += Y[r * 1920 + 100] != is || Y[r * 1920 + 1700] != is;
        for (int r = 0; r < 1080; r++) other += Y[r * 1920 + 33] != 5 || Y[r * 1920 + 1834] != 5;
        for (int x = 0; x < 1920; x++) other += Y[33 * 1920 + x] != 5 || Y[1046 * 1920 + x] != 5;
        news += is != was;
        was = is;
        usleep(4000);
    }
    __atomic_store_n(&slow_us, 0, __ATOMIC_RELAXED);
    memset(field_y, 77, sizeof field_y);
    CHECK(!plain && !torn && !other && !tired());
    CHECK(abs(3 * copied - i) <= 3);                                    /* a third of the pictures */
    CHECK(news > 10 && (!late_enough || news < i / 5));
}

/* Only pictures that are late because of us count. Then plain, and all of it anew with the next panel */
static void costs(const char *path) {
    ask(path, GOOD, now_ms());
    until(77);
    CHECK(late_pictures(40, 10000000) == 40 && !tired());    /* late anyhow: no fault of ours */
    ask(path, GOOD, now_ms());
    CHECK(late_pictures(PB_OVER_MAX - 1, 1) == PB_OVER_MAX - 1 && !tired());
    ask(path, GOOD, now_ms());
    CHECK(pictures(PB_OVER_OF / 2, 77) == PB_OVER_OF / 2);
    ask(path, GOOD, now_ms());
    CHECK(pictures(PB_OVER_OF / 2, 77) == PB_OVER_OF / 2 && !tired());                  /* now and then does not matter */
    ask(path, GOOD, now_ms());
    late_pictures(2 * PB_OVER_MAX, 1);                       /* (the count may begin anew in between) */
    CHECK(tired());
    until(-1);
    CHECK(pictures(20, -1) == 20 && told_late == 1);
    ask(path, GOOD, now_ms());
    CHECK(pictures(40, -1) == 40 && told_late == 1);         /* stays plain, and says no more */
    closes(path);
    for (int i = 0; i < 1000 && tired(); i++) usleep(4000);
    ask(path, GOOD, now_ms());
    until(77);
    CHECK(!tired() && pictures(20, 77) == 20);               /* the next panel */
}

/* Another panel: nothing of the one before, at no time */
static void another(const char *path) {
    ask(path, GOOD, now_ms());
    pictures(40, 0);
    __atomic_store_n(&slow_us, 100000, __ATOMIC_RELAXED);
    ask(path, "level=2\nx=34\ny=34\nw=400\nh=400\nr=28\n", now_ms());
    usleep(200000);                                          /* read by now */
    CHECK(pictures(100, 77) == 0 && Y[200 * 1920 + 200] == 77);
    __atomic_store_n(&slow_us, 0, __ATOMIC_RELAXED);
}

static void whole_way(void) {
    char path[] = "/tmp/panel_blur_XXXXXX";
    close(mkstemp(path));
    unlink(path);
    memset(field_y, 77, sizeof field_y); memset(field_c, 128, sizeof field_c);
    pb_start(path, weak, say);
    pb_look();
    CHECK(!PB.runs && !PB.small && picture(0) == -1);        /* nobody asked: no thread, no memory */
    ask(path, GOOD, now_ms());
    pb_look();
    CHECK(PB.runs);
    until(77);
    CHECK(pictures(60, 77) > 20);
    __atomic_store_n(&bad, 1, __ATOMIC_RELAXED);             /* a weak signal: at once plain */
    ask(path, GOOD, now_ms());
    const int64_t from = now_ms();
    until(-1);
    CHECK(now_ms() - from < 1000);
    CHECK(pictures(20, -1) == 20);                           /* and nothing is copied */
    __atomic_store_n(&bad, 0, __ATOMIC_RELAXED);
    ask(path, GOOD, now_ms());
    CHECK(pictures(40, -1) == 40);                           /* good again, for how long? */
    for (int i = 0; i < 25; i++) { home(); usleep(PB_CALM_US / 20); }
    until(77);
    CHECK(pictures(20, 77) > 15);
    ask(path, "level=0\nx=34\ny=34\nw=1800\nh=1012\nr=28\n", now_ms());
    pictures(40, 0);
    CHECK(pictures(20, 5) == 20);                            /* only measured */
    ask(path, GOOD, now_ms());
    until(77);
    CHECK(pictures(10, 77) > 5);
    hangs();
    usleep(1000 * PB_OLD_MS);                                /* the home screen hangs */
    CHECK(pictures(20, -1) == 20);
    CHECK(told_soft && told_plain);
    ask(path, GOOD, now_ms());
    pictures(40, 0);
    closes(path);                                            /* the panel is closed */
    const int64_t closed = now_ms();
    until(-1);
    CHECK(picture(0) == -1 && now_ms() - closed < 1000);     /* long before its last word is old */
    ask(path, GOOD, now_ms());
    until(77);
    CHECK(pictures(20, 77) > 5);
    behind(path, 0, 0);
    behind(path, 60000, 1);
    another(path);
    costs(path);
    pb_stop();
    closes(path);
}

static double ms_of(void (*f)(void), int n) {
    double best = 1e9;
    for (int k = 0; k < 5; k++) {
        const uint64_t t = pb_us();
        for (int i = 0; i < n; i++) f();
        const double d = (pb_us() - t) / 1e3 / n;
        if (d < best) best = d;
    }
    return best;
}
static const pb_ask_t LARGE = { 3, 34, 34, 1800, 1012, 28, 0, 0 };
static void t_make(void) { pb_make(&in, &LARGE, &out); }
static void t_lay(void) { for (int r = 0; r < 1080; r += 12) pb_lay(&out, Y, C, 1920, r, r + 12); }
static void t_field(void) { pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080); }
static uint8_t band[12][1920];
static void t_row(void) { for (int r = 0; r < 90; r++) pb_row(r, band[0], band[8], 1920, 960); }

static void times(void) {
    PB.small = calloc(3, sizeof *PB.small);
    in.cols = 120; in.rows = 90; in.w = 1920; in.h = 1080;
    t_make();
    printf("softening %.3f ms, laying %.3f ms, copy of a field %.3f ms, of 90 rows %.3f ms\n", ms_of(t_make, 50), ms_of(t_lay, 50), ms_of(t_field, 200), ms_of(t_row, 200));
}

static int still(const char *from, const char *to, int level) {
    FILE *f = fopen(from, "rb");
    if (!f || fread(Y, 1920, 1080, f) != 1080 || fread(C, 1920, 540, f) != 540) return 1;
    fclose(f);
    /* as HDZero: 960x720 stretched, cells of 16x12 */
    in.cols = 120; in.rows = 90; in.w = 1920; in.h = 1080; in.born = 1;
    for (int r = 0; r < 90; r++) for (int c = 0; c < 120; c++) {
        unsigned l = 0, u = 0, v = 0;
        for (int y = 0; y < 12; y++) for (int x = 0; x < 16; x++) l += Y[(r * 12 + y) * 1920 + c * 16 + x];
        for (int y = 0; y < 6; y++) for (int x = 0; x < 8; x++) { u += C[(r * 6 + y) * 1920 + c * 16 + 2 * x]; v += C[(r * 6 + y) * 1920 + c * 16 + 2 * x + 1]; }
        in.p[0][r][c] = (uint8_t)(l / 192); in.p[1][r][c] = (uint8_t)(u / 48); in.p[2][r][c] = (uint8_t)(v / 48);
    }
    const pb_ask_t a = { level, 34, 34, 1800, 1012, 28, 0, 0 };
    if (!pb_make(&in, &a, &out)) return 1;
    t_lay();
    f = fopen(to, "wb");
    if (!f) return 1;
    fwrite(Y, 1920, 1080, f); fwrite(C, 1920, 540, f);
    return fclose(f);
}

int main(int argc, char **argv) {
    if (argc == 5 && !strcmp(argv[1], "still")) return still(argv[2], argv[3], atoi(argv[4]));
    if (argc == 2 && !strcmp(argv[1], "time")) { times(); return 0; }
    requests();
    lies(1920, 1080, 120, 90);
    lies(1440, 1080, 160, 72);
    lies(1920, 1072, 120, 67);
    lies(1024, 768, 160, 60);
    softens();
    steps();
    moves(120, 90);
    moves(160, 72);
    moves(240, 135);
    edge();
    whole_way();
    if (!failed) puts("ok");
    return failed;
}
