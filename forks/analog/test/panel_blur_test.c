/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* panel_blur.h: what the home screen may ask for, where the softened rows go, and that it gives way. With "time" as an argument
 * also how long it takes here; with "still IN OUT PX" the panel's part of an NV12 picture of 1920x1080 is softened */
/* The rules are tested, not this computer's speed: so much time that it is never too slow. Its own thread is made slow by the clock that
 * it reads around its work */
#define PB_DRAW_US 1000000
#define PB_REST_US 2000000       /* as short as a test can wait for */
#define PB_REST_MOST 8000000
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
static int told_soft, told_plain, told_late, told_off, told_again, told_why, told_weak;
static void say(const char *t) {
    lines++;
    told_soft |= strstr(t, "pictures softened") != NULL;
    told_late += strstr(t, "it made pictures late, cheaper") != NULL;
    told_off += strstr(t, "late again, plain for") != NULL;
    told_again += strstr(t, "tried again") != NULL;
    told_why += strstr(t, "1800x1012, not drawn: it made pictures late") != NULL;
    told_weak += strstr(t, "not drawn: weak signal") != NULL;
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
    CHECK(a.px == 0 && pb_far(&a) == 30);
    CHECK(pb_ask_read(GOOD "px=25\nat=1000\n", 1400, &a) && a.level == 2 && pb_far(&a) == 25);
    CHECK(pb_ask_read(GOOD "px=1\nat=1000\n", 1400, &a) && pb_far(&a) == 1);
    static const char *const NONSENSE[] = { GOOD "px=201\nat=1000\n", GOOD "px=-3\nat=1000\n", GOOD "px=x\nat=1000\n" };
    for (int i = 0; i < 3; i++) CHECK(pb_ask_read(NONSENSE[i], 1400, &a) && pb_far(&a) == 30);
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
static void size(int cols, int rows, int w, int h) {
    in.cols[0] = in.cols[1] = cols; in.rows[0] = in.rows[1] = rows; in.w = w; in.h = h; in.born = 1;
}

/* A plain picture stays what it is, and nothing outside the panel is touched, corners included */
static void lies(int w, int h, int cols, int rows) {
    const pb_ask_t a = { 3, 34, 34, 1800, 1012, 28, 0, 0 };
    size(cols, rows, w, h);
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

/* The small copies that the receivers make for a radius, as columns and rows of Y: Analog, fpvOS */
static void copy_of(int who, int px, int *cols, int *rows) {
    const int step = px < PB_FINE ? 0 : px < PB_MIDDLE ? 1 : 2;
    static const int OF[2][3][2] = { { { 640, 288 }, { 320, 144 }, { 160, 72 } }, { { 480, 272 }, { 240, 136 }, { 240, 136 } } };
    *cols = OF[who][step][0]; *rows = OF[who][step][1];
}

/* An edge at each place that it can have within a cell. So many px it is blurred, as measured from all of them, and how far it is from
 * the book at most, of 200, on average of these places */
static double edge_of(int cols, int rows, int px, int down, double *off, int *bend, int *falls) {
    enum { LOW = 30, HIGH = 230 };
    static double all[1920];
    const int len = down ? 1080 : 1920, n = down ? rows : cols, places = (len + n - 1) / n;
    double sum = 0, far = 0;
    memset(all, 0, sizeof all);
    *bend = *falls = 0;
    for (int at = 0; at < places; at++) {
        const double edge = len / 2 + at;
        size(cols, rows, 1920, 1080);
        for (int r = 0; r < rows; r++) for (int c = 0; c < cols; c++) {
            const double from = (down ? r : c) * (double)len / n, to = from + (double)len / n, dark = edge <= from ? 0 : edge >= to ? 1 : (edge - from) / (to - from);
            in.p[0][r][c] = (uint8_t)(HIGH - (HIGH - LOW) * dark + .5);
        }
        const pb_ask_t a = { 1, 0, 0, 1920, 1080, 0, 0, px };
        CHECK(pb_make(&in, &a, &out));
        pb_lay(&out, Y, C, 1920, 0, 1080);
        #define AT(i) (down ? Y[(i) * 1920 + 700] : Y[500 * 1920 + (i)])
        for (int i = 1; i < len; i++) {
            const double d = AT(i) - AT(i - 1), m = i - edge;
            *falls += AT(i) < AT(i - 1) - (px < 4 ? 20 : 0);        /* the sharper cells overshoot a little */
            if (i < len - 1 && abs(AT(i - 1) + AT(i + 1) - 2 * AT(i)) > *bend) *bend = abs(AT(i - 1) + AT(i + 1) - 2 * AT(i));
            if (fabs(m) < 6 * px + 20) { sum += d; far += d * m * m; }
            if (i + at < len) all[i] += AT(i + at);
        }
    }
    *off = 0;
    for (int i = len / 4; i < len * 3 / 4 && px <= 25; i++) *off = fmax(*off, fabs(all[i] / places - (LOW + HIGH) / 2. - (HIGH - LOW) / 2. * erf((i + .5 - len / 2) / px / sqrt(2))));
    return sqrt(far / sum);
}

/* Each radius is as wide as it says, whoever made the small copy, across and down, and each step of the setting is one */
static void radius(void) {
    static int PX[25 + 4] = { [25] = 30, 50, 75, 100 };
    for (int i = 0; i < 25; i++) PX[i] = i + 1;
    for (int who = 0; who < 2; who++) for (int down = 0; down < 2; down++) {
        double was = 0;
        for (unsigned n = 0; n < sizeof PX / sizeof *PX; n++) {
            int cols, rows, bend, falls;
            double off;
            copy_of(who, PX[n], &cols, &rows);
            const double wide = edge_of(cols, rows, PX[n], down, &off, &bend, &falls);
            if (getenv("SHOW")) printf("%dx%d, %d px, %s: %.2f px, at most %.1f of 200 off, bend %d, falls %d\n", cols, rows, PX[n], down ? "down" : "across", wide, off, bend, falls);
            CHECK(fabs(wide - PX[n]) <= (PX[n] <= 25 ? 0.7 : 0.05 * PX[n]) && !falls);
            CHECK(PX[n] > 25 || (wide - was > 0.4 && wide - was < 1.6));
            CHECK(off <= (PX[n] < 3 ? 40 : 7) && (PX[n] < 5 || bend <= (PX[n] < 10 ? 8 : 4)));
            was = wide;
        }
    }
}

/* A wall that gets lighter very slowly: no bands. Never a step of more than one, and nowhere off by more than that */
static void bands(void) {
    for (int px = 1; px <= 25; px++) {
        int cols, rows, step = 0;
        double off = 0;
        copy_of(1, px, &cols, &rows);
        size(cols, rows, 1920, 1080);
        for (int r = 0; r < rows; r++) for (int c = 0; c < cols; c++) in.p[0][r][c] = (uint8_t)(60 + 40 * (c + .5) / cols + 20 * (r + .5) / rows + .5);
        const pb_ask_t a = { 1, 0, 0, 1920, 1080, 0, 0, px };
        CHECK(pb_make(&in, &a, &out));
        pb_lay(&out, Y, C, 1920, 0, 1080);
        for (int y = 100; y < 980; y++) for (int x = 100; x < 1820; x++) {
            const int v = Y[y * 1920 + x], d = abs(v - Y[y * 1920 + x - 1]), e = abs(v - Y[(y - 1) * 1920 + x]);
            step = d > step ? d : e > step ? e : step;
            off = fmax(off, fabs(v - (60 + 40 * (x + .5) / 1920 + 20 * (y + .5) / 1080)));
        }
        if (getenv("SHOW")) printf("a slope, %d px: steps of %d, at most %.1f off\n", px, step, off);
        CHECK(step <= 1 && off <= 1.5);
    }
}

/* All of the panel is the blurred picture, whatever its darkness and transparency: they are Home's, and nobody tells them here */
static void whole(void) {
    static uint8_t other[1080 * 1920];
    const pb_ask_t a = { 2, 34, 34, 1800, 1012, 28, 0, 5 };
    copy_of(0, 5, &in.cols[0], &in.rows[0]);
    size(in.cols[0], in.rows[0], 1920, 1080);
    for (int r = 0; r < in.rows[0]; r++) for (int c = 0; c < in.cols[0]; c++) in.p[0][r][c] = (r ^ c) & 8 ? 200 : 30;
    CHECK(pb_make(&in, &a, &out));
    memset(Y, 0, sizeof Y);
    pb_lay(&out, Y, C, 1920, 0, 1080);
    memcpy(other, Y, sizeof other);
    memset(Y, 255, sizeof Y);                                 /* another sharp picture below: not one pixel of the panel knows it */
    pb_lay(&out, Y, C, 1920, 0, 1080);
    int seen = 0;
    for (int r = 62; r < 1018; r++) seen += memcmp(Y + r * 1920 + 34, other + r * 1920 + 34, 1800) != 0;
    CHECK(!seen);
}

/* A room: dark, with a lamp, a window at the very edge and stripes of 8 cells, moved by x pixels */
static void room(int x, int cols, int rows) {
    size(cols, rows, 1920, 1080);
    for (int r = 0; r < rows; r++) for (int c = 0; c < cols; c++) {
        const int px = (c * 1920 + 960) / cols + x, py = (r * 1080 + 540) / rows;
        const int v = px > 1700 && py < 500 ? 250 : (px - 600) * (px - 600) + (py - 400) * (py - 400) < 3600 ? 255 : (px / 64 + py / 200) & 1 ? 60 : 20;
        in.p[0][r][c] = (uint8_t)v; in.p[1][r][c] = (uint8_t)(v / 2); in.p[2][r][c] = 128;
    }
}

/* The picture moves by a cell: no place jumps by more than what lies there may bring, and there is no step between the cells */
static void moves(int who) {
    static uint8_t was[PB_ROWS][PB_W];
    static const int PX[] = { 20, 40, 100 };
    for (int n_px = 0; n_px < 3; n_px++) {
        const int px = PX[n_px];
        const pb_ask_t a = { 1, 0, 0, 1920, 1080, 0, 0, px };
        int cols, rows;
        copy_of(who, px, &cols, &rows);
        int jump = 0, side = 0, down_ = 0, kink = 0;
        for (int n = 0; n < 12; n++) {
            room(n * (1920 / cols), cols, rows);
            CHECK(pb_make(&in, &a, &out));
            for (int r = 0; r < pb_cells(out.span[0]); r++) for (int x = 0; x < 1920; x++) {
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
        if (getenv("SHOW")) printf("%dx%d %d px: a cell further %d, beside %d, below %d, bend %d\n", cols, rows, px, jump, side, down_, kink);
        CHECK(jump <= 235 * (1920 / cols) * 2 / (5 * px) + 6);     /* what an edge of 235 brings there */
        CHECK(side <= 235 * 2 / (5 * px) + 2 && down_ <= 235 * 2 / (5 * px) + 2 && kink <= 3);
    }
}

/* What is bright outside the picture's own area does not exist, and what is at its edge stays there: a mirror, no stripe */
static void edge(void) {
    const pb_ask_t a = { 3, 34, 34, 1800, 1012, 28, 0, 0 };
    size(160, 72, 1440, 1080);
    memset(in.p[0], 255, sizeof in.p[0]);
    for (int r = 0; r < 72; r++) memset(in.p[0][r], r < 71 ? 100 : 101, 160);
    CHECK(pb_make(&in, &a, &out));
    for (int x = 0; x < out.w; x++) CHECK(out.luma[pb_cells(out.span[0]) / 2][x] == 100);
}

static uint8_t field_y[288][640], field_c[2][288][320];

/* The small copies, fine to coarse: each cell is the middle of what lies there. Slopes, so that a cell taken from elsewhere is seen */
static void copies(void) {
    PB.small = calloc(3, sizeof *PB.small);
    PB.copies = 1;
    for (int r = 0; r < 288; r++) for (int i = 0; i < 640; i++) {
        field_y[r][i] = (uint8_t)(i / 4 + r / 4);
        field_c[0][r][i / 2] = (uint8_t)(i / 4); field_c[1][r][i / 2] = (uint8_t)(r / 2);
    }
    for (PB.step = 0; PB.step < 3; PB.step++) {
        const pb_small_t *s = &PB.small[PB.in.back];
        double off = 0;
        #define NEAR(is, book) off = fmax(off, fabs((double)(is) - (book)))
        pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080);
        CHECK(s->cols[0] == 640 >> PB.step && s->rows[0] == 288 >> PB.step);
        for (int r = 0; r < s->rows[0]; r++) for (int i = 0; i < s->cols[0]; i++) NEAR(s->p[0][r][i], (i + .5) * 160 / s->cols[0] + (r + .5) * 72 / s->rows[0]);
        for (int r = 0; r < s->rows[1]; r++) for (int i = 0; i < s->cols[1]; i++) { NEAR(s->p[1][r][i], (i + .5) * 160 / s->cols[1]); NEAR(s->p[2][r][i], (r + .5) * 144 / s->rows[1]); }
        CHECK(off < 2.1);
    }
    free(PB.small);
    PB.small = NULL;
    PB.copies = PB.step = 0;
}

static uint32_t lateness;
static int round_slow;           /* as fpvOS says it */
/* A picture as the viewers draw it; how many of its panel's middle came out softened */
static int picture(uint32_t us) {
    home();
    memset(Y, 5, sizeof Y);
    const int panel = pb_begin(1920, 1080);
    if (panel) {
        for (int r = 0; r < 1080; r += 12) { pb_fresh(r, r + 12); pb_rows(Y, C, 1920, r, r + 12); }
        pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080);
        if (round_slow) pb_slow();
        pb_end(1, us, lateness);
    } else pb_plain(lateness);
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
    CHECK(copied >= i / PB_SELDOM - 1);                                  /* as many as our thread has time for, never fewer than that */
    CHECK(news > 10 && (!late_enough || news < i / 5));
}

/* The panel is closed, and another one opened */
static void reopened(const char *path) {
    closes(path);
    usleep(3 * PB_POLL_US);
    ask(path, GOOD, now_ms());
}

/* As many late pictures as it takes */
static void too_late(void) {
    const int eco = PB.eco;
    for (int i = 0; i < PB_SETTLE + PB_OVER_OF && !tired() && !PB.off && PB.eco == eco; i++) late_pictures(1, 1);
}

/* Our thread stands still, and the panel is closed: nobody lifts the softened rows but the picture's thread. No video is another matter:
 * the first picture after it is soft */
static void hung(const char *path) {
    ask(path, GOOD, now_ms());
    until(77);
    for (int i = 0; i < 20; i++) { home(); usleep(100000); }
    CHECK(picture(1000) == 77);
    until(77);
    __atomic_store_n(&slow_us, 2000000, __ATOMIC_RELAXED);
    pictures(20, 77);
    closes(path);
    const int64_t from = now_ms();
    while (picture(1000) == 77 && Y[540 * 1920 + 900] == 77 && now_ms() - from < 5000) usleep(4000);
    CHECK(now_ms() - from < PB_HUNG_US / 1000 + 300);
    __atomic_store_n(&slow_us, 0, __ATOMIC_RELAXED);
    until(-1);
    reopened(path);
    until(77);
}

/* The processor is full: every picture is late. Both steps are taken within so many, however often some are late without a panel */
static void full(const char *path) {
    pb_stop();
    pb_start(path, weak, say);
    PB.least = 1;
    ask(path, GOOD, now_ms());
    pb_look();
    until(77);
    __atomic_store_n(&PB.usual, 2 * PB_OVER_MAX, __ATOMIC_RELAXED);
    lateness = 1;
    int n = 0;
    while (n < 1000 && picture(1000) != -1) { n++; usleep(4000); }
    lateness = 0;
    CHECK(PB.eco && PB.off && n >= PB_FULL && n < 2 * PB_FULL + 60);        /* (our thread hears of it 50 ms later) */
}

/* Only pictures that are late because of us count, and more of them than without a panel. Then cheaper, with no plain picture in
 * between, also behind the next panel. Once more, and it is plain, but only for a while. One stall is no reason */
static void costs(const char *path) {
    closes(path);
    until(-1);
    for (int i = 0; i < 2 * PB_OVER_OF; i++) picture(1000);  /* never late without a panel */
    ask(path, GOOD, now_ms());
    until(77);
    CHECK(!PB.eco);
    CHECK(late_pictures(40, 10000000) == 40 && !tired());    /* late anyhow: no fault of ours */
    CHECK(late_pictures(PB_OVER_MAX - 1, 1) == PB_OVER_MAX - 1 && !tired());
    CHECK(pictures(PB_OVER_OF, 77) == PB_OVER_OF && !tired() && !PB.eco);        /* now and then does not matter */
    CHECK(late_pictures(PB_APART, 1) == PB_APART && !tired());                    /* one stall */
    CHECK(pictures(2 * PB_OVER_OF, 77) == 2 * PB_OVER_OF && !PB.eco);
    round_slow = 1;
    CHECK(pictures(PB_APART, 77) == PB_APART && !tired() && !PB.eco);
    round_slow = 0;
    CHECK(pictures(PB_OVER_OF, 77) == PB_OVER_OF && !PB.eco);
    too_late();
    CHECK(late_pictures(PB_SETTLE - 1, 1) == PB_SETTLE - 1 && !PB.off);           /* the same trouble does not count for both steps */
    CHECK(pictures(PB_OVER_OF / 2, 77) == PB_OVER_OF / 2);
    CHECK(PB.eco && !PB.off && told_late == 1 && !told_off);
    for (int r = 62; r < 1018; r += 7) CHECK(Y[r * 1920 + 40] == 77 && Y[r * 1920 + 1830] == 77);
    closes(path);
    until(-1);
    ask(path, GOOD, now_ms());
    until(77);
    CHECK(PB.eco && pictures(20, 77) == 20);
    too_late();
    until(-1);
    CHECK(told_late == 1 && told_off == 1 && !told_again && pictures(40, -1) == 40);
    closes(path);
    usleep(3 * PB_POLL_US);
    ask(path, GOOD, now_ms());
    CHECK(pictures(40, -1) == 40 && told_why == 1);          /* another panel, too soon */
    for (const int64_t end = now_ms() + 3 * PB_REST_US / 2000; now_ms() < end;) CHECK(pictures(20, -1) == 20);      /* open: one look */
    CHECK(!told_again);
    reopened(path);                                          /* the next one is soft, in the cheaper way */
    until(77);
    CHECK(told_again == 1 && PB.eco && pictures(20, 77) == 20);
    too_late();
    until(-1);
    const int64_t from = now_ms();
    while (now_ms() - from < 3 * PB_REST_US / 2000) { reopened(path); CHECK(pictures(40, 77) == 0); }
    CHECK(told_off == 2 && told_again == 1);                 /* longer than before */
    while (now_ms() - from < 5 * PB_REST_US / 2000) picture(1000);
    reopened(path);
    until(77);
    CHECK(told_again == 2);
    full(path);
    pb_stop();
    pb_start(path, weak, say);                               /* the next receiver */
    PB.least = 1;
    ask(path, GOOD, now_ms());
    pb_look();
    until(77);
    CHECK(!PB.eco && !PB.off && pictures(20, 77) == 20);
    closes(path);
    until(-1);
    for (int i = 0; i < 2 * PB_OVER_OF; i++) { lateness = i % 60 == 0; picture(1000); }  /* now and then late by itself: 5 of 300 */
    lateness = 0;
    ask(path, GOOD, now_ms());
    until(77);
    late_pictures(PB_OVER_MAX, 1);
    CHECK(pictures(40, 77) == 40 && !PB.eco);                /* as many as that are no news */
    too_late();
    pictures(40, 77);
    CHECK(PB.eco);
}

/* What was finished while the picture was drawn above the panel lies over this one, not over the next */
static void fresh(const char *path) {
    closes(path);
    until(-1);
    usleep(3 * PB_POLL_US);
    ask(path, "level=2\npx=30\nx=34\ny=600\nw=1800\nh=400\nr=28\n", now_ms());
    for (int i = 0; i < 3000 && !PB.now; i++) { home(); if (pb_begin(1920, 1080)) { if (PB.now) break; pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080); pb_end(1, 1, 0); } usleep(4000); }
    CHECK(PB.now);
    const uint64_t was = PB.now ? PB.now->born : 0;
    PB.copies = 1;
    pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080);
    PB.small[PB.in.back].born = pb_us();
    pb_give(&PB.in);
    for (int i = 0; i < 1000 && !(__atomic_load_n(&PB.out.mid, __ATOMIC_ACQUIRE) & 4); i++) usleep(4000);
    pb_fresh(0, 12);
    CHECK(PB.now && PB.now->born == was);                    /* not yet */
    pb_fresh(588, 612);
    CHECK(PB.now && PB.now->born > was);
    pb_end(0, 1, 0);
    /* a narrower picture as high: what is finished by then for the wide one is too wide for it */
    for (int i = 0; i < 1000 && PB.now == NULL; i++) {
        home();
        if (!pb_begin(1440, 1080)) break;
        if (PB.now) break;
        PB.copies = 1;
        pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1440, 1080);
        pb_end(1, 1, 0);
        usleep(4000);
    }
    CHECK(PB.now && PB.now->x + PB.now->w <= 1440);
    PB.copies = 1;
    pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080);
    PB.small[PB.in.back].born = pb_us();
    pb_give(&PB.in);
    for (int i = 0; i < 1000 && !(__atomic_load_n(&PB.out.mid, __ATOMIC_ACQUIRE) & 4); i++) usleep(4000);
    pb_fresh(588, 612);
    CHECK(!PB.now);
    pb_end(0, 1, 0);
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
    PB.least = 1;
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
    closes(path);
    usleep(3 * PB_POLL_US);
    ask(path, GOOD, now_ms());
    CHECK(pictures(40, -1) == 40 && told_weak == 1);         /* a panel opened then */
    __atomic_store_n(&bad, 0, __ATOMIC_RELAXED);
    ask(path, GOOD, now_ms());
    CHECK(pictures(40, -1) == 40);                           /* good again, for how long? */
    for (int i = 0; i < 25; i++) { home(); usleep(PB_CALM_US / 20); }
    CHECK(pictures(100, -1) == 100);                         /* the panel that has become plain stays so */
    reopened(path);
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
    hung(path);
    fresh(path);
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
static pb_ask_t LARGE = { 3, 34, 34, 1800, 1012, 28, 0, 0 };
static void t_make(void) { pb_make(&in, &LARGE, &out); }
static void t_lay(void) { for (int r = 0; r < 1080; r += 12) pb_lay(&out, Y, C, 1920, r, r + 12); }
static void t_field(void) { pb_field(field_y[0], field_c[0][0], field_c[1][0], 288, 1920, 1080); }

static void times(void) {
    static const int PX[] = { 1, 2, 4, 5, 7, 8, 10, 15, 20, 23, 25, 60 };
    enum { N = sizeof PX / sizeof *PX };
    PB.small = calloc(3, sizeof *PB.small);
    PB.copies = 1;
    for (int i = 0; i < N; i++) {
        PB.step = PX[i] < PB_FINE ? 0 : PX[i] < PB_MIDDLE ? 1 : 2;
        const double field = ms_of(t_field, 200);
        PB.in.back = 0;
        t_field();
        in = PB.small[0];
        LARGE.px = PX[i];
        t_make();
        printf("%3d px: softening %.3f ms, laying %.3f ms, copy of a field %.3f ms\n", PX[i], ms_of(t_make, 50), ms_of(t_lay, 50), field);
        PB.eco = 1;
        if (i == N - 1) printf("laying, cheap: %.3f ms\n", ms_of(t_lay, 50));
        PB.eco = 0;
    }
}

static int still(const char *from, const char *to, int px) {
    FILE *f = fopen(from, "rb");
    if (!f || fread(Y, 1920, 1080, f) != 1080 || fread(C, 1920, 540, f) != 540) return 1;
    fclose(f);
    int cols, rows;                                          /* as Analog's small copy */
    copy_of(0, px, &cols, &rows);
    size(cols, rows, 1920, 1080);
    for (int r = 0; r < rows; r++) for (int c = 0; c < cols; c++) {
        unsigned l = 0, u = 0, v = 0, n = 0, m = 0;
        for (int y = r * 1080 / rows; y < (r + 1) * 1080 / rows; y++) for (int x = c * 1920 / cols; x < (c + 1) * 1920 / cols; x++) {
            l += Y[y * 1920 + x]; n++;
            u += C[y / 2 * 1920 + (x & ~1)]; v += C[y / 2 * 1920 + (x | 1)]; m++;
        }
        in.p[0][r][c] = (uint8_t)(l / n); in.p[1][r][c] = (uint8_t)(u / m); in.p[2][r][c] = (uint8_t)(v / m);
    }
    const pb_ask_t a = { 2, 34, 34, 1800, 1012, 28, 0, px };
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
    radius();
    bands();
    whole();
    for (int who = 0; who < 2; who++) moves(who);
    edge();
    copies();
    whole_way();
    if (!failed) puts("ok");
    return failed;
}
