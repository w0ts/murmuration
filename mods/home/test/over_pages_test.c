/* over.c and behind.h themselves, without a display: many pages of which a part is new, one after the other, through next_frame(). What is
 * in the picture then is what it is when nothing is remembered of the pages before. Home draws the next one in the middle of that, too, and in
 * the middle of ahead(), which must leave the picture that is shown alone. Says a sum of all that was drawn: with BH_PLAIN it is the
 * same. A fault: where, and 1.
 *
 *     over_pages_test <a file that is there> <turns>
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#define PLANES "none"
#define HEAP "none"
#define RUN "none"
#include "../over/behind.h"
#include "tg_popup.h"
/* Home may draw a little between any two rows of a button, and right before anybody looks whether it has */
static void home_draws(void);
#define bh_button(...) (home_draws(), bh_button(__VA_ARGS__))
#define tg_popup_end(...) (home_draws(), tg_popup_end(__VA_ARGS__))
#define main over_main
#include "../over/over.c"
#undef main
#undef tg_popup_end
#undef bh_button

static uint64_t g_sum = 14695981039346656037u;
static int from_to(int a, int b) { return a + rand() % (b - a + 1); }
static int less(int a, int b) { return a < b ? a : b; }
static void add(const uint32_t *px, size_t n) { for (size_t i = 0; i < n; i++) g_sum = (g_sum ^ px[i]) * 1099511628211u; }

/* Premultiplied, as Home writes them */
static uint32_t colour(void) {
    const int a = from_to(0, 3) ? from_to(0, 255) : 255;
    return (uint32_t)a << 24 | (uint32_t)from_to(0, a) << 16 | (uint32_t)from_to(0, a) << 8 | (uint32_t)from_to(0, a);
}

/* Another room: each cell for itself, as bright or dark as it can be */
static void room(int cell, int x, int y) {
    bh_t *b = &g_behind;
    b->cell = cell;
    b->x = x;
    b->y = y;
    for (int r = 0; r < BH_SH; r++) for (int i = 0; i < BH_SW; i++) b->cells[0][r][i] = rand() & 64 ? 255 : 0;
    for (int c = 1; c < 3; c++) for (int r = 0; r < BH_SH / 2; r++) for (int i = 0; i < BH_SW / 2; i++) b->cells[c][r][i] = rand() & 64 ? 255 : 0;
}

/* Button i of twelve, somewhere in its own field, also beyond the edges of the screen. They do not touch */
static bh_rect in_field(int i) {
    const int x = i % 4 * 480, y = i / 4 * 360, x0 = from_to(i % 4 ? 0 : -60, 200), y0 = from_to(i > 3 ? 0 : -60, 200);
    bh_rect k = { x + x0, y + y0, from_to(61, (i % 4 == 3 ? 560 : 480) - x0), from_to(61, (i > 7 ? 440 : 360) - y0), 0 };
    if (!from_to(0, 3) && x0 >= 0 && y0 >= 0) { k.w = from_to(1, 9); k.h = from_to(1, 9); }
    k.r = from_to(0, less(k.w, k.h) / 2);
    return k;
}
/* Anywhere, one on another */
static bh_rect anywhere(void) {
    const int w = from_to(1, 600), h = from_to(1, 400);
    return (bh_rect){ from_to(1 - w, W - 1), from_to(1 - h, H - 1), w, h, from_to(0, less(w, h) / 2) };
}
static void buttons(int overlap) {
    g_behind.n = from_to(0, 12);
    for (int i = 0; i < g_behind.n; i++) g_behind.rect[i] = overlap ? anywhere() : in_field(i);
}

/* The page that Home is drawing: one of `often` calls takes it a step further. 0: it draws nothing. left: rows, 0: no page is begun */
static struct { tg_popup_hdr *p; uint32_t *card; int often, left; tg_popup_rect area; } g_home;
static void home_steps(void) {
    tg_popup_hdr *p = g_home.p;
    tg_popup_rect *a = &g_home.area;
    if (!g_home.left) {
        a->x0 = from_to(0, W - 1); a->y0 = from_to(0, p->h - 1);
        a->x1 = less(W, a->x0 + from_to(1, 500)); a->y1 = less(p->h, a->y0 + from_to(1, 200));
        const uint32_t one = colour();
        for (int y = a->y0; y < a->y1; y++) for (int x = a->x0; x < a->x1; x++) g_home.card[y * W + x] = x % 90 < 20 && (x ^ y) & 4 ? ~one | 0xff000000u : one;
        g_home.left = a->y1 - a->y0;
        p->seq++;
        return;
    }
    for (int n = from_to(1, 80); n > 0 && g_home.left; n--, g_home.left--) {
        const size_t at = (size_t)(a->y1 - g_home.left) * W + (size_t)a->x0;
        memcpy(tg_popup_pixels(p) + at, g_home.card + at, (size_t)(a->x1 - a->x0) * 4);
    }
    if (g_home.left) return;
    p->dx0 = a->x0; p->dy0 = a->y0; p->dx1 = a->x1; p->dy1 = a->y1;
    p->seq++;
}
static void home_draws(void) { if (g_home.often && !from_to(0, g_home.often)) home_steps(); }
static void home_ends(void) { for (g_home.often = 0; g_home.left;) home_steps(); }

static int differ(const char *what, int turn, const uint32_t *is, const uint32_t *should, int y0, int y1) {
    for (int at = y0 * W; at < y1 * W; at++) if (is[at] != should[at]) {
        printf("%s, turn %d: %d,%d is %08x and should be %08x\n", what, turn, at % W, at / W, is[at], should[at]);
        return 1;
    }
    return 0;
}

/* Picture i against page and buttons of now */
static int wrong(const char *what, int turn, int i, const tg_popup_hdr *p) {
    static uint32_t should[W * H];
    memcpy(should + p->y * W, tg_popup_pixels((tg_popup_hdr *)p), (size_t)p->h * STRIDE);
    for (int line = p->y; line < p->y + p->h; line++) bh_lay(&g_behind, should + line * W, line);
    return differ(p->h == H ? what : "a page that is not as high as the screen", turn, g_frame[i].px, should, p->y, p->y + p->h);
}

/* Picture i is shown, and nobody waits. in: pages that came in the middle */
static int rests(int turn, int i, const tg_popup_hdr *p, uint32_t have, int *in) {
    static uint32_t shown[W * H];
    memcpy(shown, g_frame[i].px, SIZE);
    g_home.often = from_to(0, 1) ? from_to(1, 2000) : 0;
    ahead(p, have);
    if (differ("the picture that is shown, when the other one was drawn ahead", turn, g_frame[i].px, shown, 0, H)) return 1;
    if (g_frame[1 - i].busy) { printf("turn %d: the picture drawn ahead is kept\n", turn); return 1; }
    if (p->seq != have) { ++*in; return 0; }
    if (stale(1 - i) || !as_there(1 - i, have)) { printf("turn %d: not all was drawn ahead\n", turn); return 1; }
    return wrong("a picture drawn ahead", turn, 1 - i, p);
}

/* `y`, `h`: where the page lies, as wide as the screen */
static int pages(int turns, int y, int h) {
    static uint32_t card[W * H];
    int in = 0, late = 0;
    tg_popup_hdr *p = calloc(1, sizeof *p + SIZE);
    uint32_t have = 0;
    if (!p) return 1;
    *p = (tg_popup_hdr){ .magic = TG_POPUP_MAGIC, .y = y, .w = W, .h = h };
    memset(card, 0, sizeof card);
    tg_popup_write_card(p, card, W, 1);
    memset(g_known, 0, sizeof g_known);                     /* as in a program that has just begun */
    memset(&g_runs, 0, sizeof g_runs);
    for (int i = 0; i < FRAMES; i++) { g_frame[i].seq = 0; g_frame[i].busy = 0; g_frame[i].n = 0; }
    const unsigned parts = g_drawn.parts;
    g_home = (__typeof__(g_home)){ .p = p, .card = card };
    for (int turn = 0; turn < turns; turn++) {
        const int what = turn ? from_to(0, 9) : 9;
        for (int left = what < 7 ? from_to(1, 4) : 0; left > 0; left--) {      /* more than one: pages that nobody has seen */
            const int x0 = from_to(0, W - 1), y0 = from_to(0, h - 1), x1 = less(W, x0 + from_to(1, 500)), y1 = less(h, y0 + from_to(1, 200));
            const uint32_t one = colour(), signs = from_to(0, 2) ? one : colour();
            for (int r = y0; r < y1; r++) for (int x = x0; x < x1; x++) card[r * W + x] = x % 90 < 20 && (x ^ r) & 4 ? signs : one;
            const tg_popup_rect area = { x0, y0, x1, y1 };
            tg_popup_write_areas(p, card, W, 1, &area, 1);
            if (from_to(0, 1)) know(p, p->seq);
        }
        if (what > 6) {                                     /* other places, another room, or both */
            if (what != 8) buttons(!from_to(0, 4));
            if (what != 7) { g_behind.px = from_to(1, BH_MOST); room(g_behind.px <= 7 && from_to(0, 1) ? 2 : 4, from_to(-60, 60), from_to(-60, 60)); }
            g_behind.ground++;
            bh_blur(&g_behind);
            have = 0;
        }
        g_home.often = from_to(0, 1) ? from_to(1, 4000) : 0;
        const uint32_t before = p->seq;
        int i = next_frame(p, &have);
        late += p->seq != before;
        if (i < 0) {                                        /* Home was in the middle of a page, or it is one like the one before */
            home_ends();
            if ((i = next_frame(p, &have)) < 0) continue;
        }
        if (wrong("a page", turn, i, p)) return 1;
        add(g_frame[i].px + y * W, (size_t)h * W);
        const int shown = from_to(0, 3) ? i : 1 - i;        /* mostly in turn; or it was not shown */
        g_frame[shown].busy = 1;
        g_frame[1 - shown].busy = 0;
        if (shown == i && from_to(0, 1) && rests(turn, i, p, have, &in)) return 1;
        home_ends();
    }
    free(p);
    if (h == H && (int)(g_drawn.parts - parts) < turns / 4) { printf("only %u of %d pages were drawn in part\n", g_drawn.parts - parts, turns); return 1; }
    if (h == H && (in < turns / 40 || late < turns / 40)) { printf("only %d pages came in the middle of ahead(), and %d of next_frame()\n", in, late); return 1; }
    return 0;
}

/* What is behind a button is what is there behind one that is as large as the screen: no cell around it is missing */
static int alone(int turns) {
    static uint32_t is[W * H], should[W * H];
    for (int turn = 0; turn < turns; turn++) {
        bh_rect each[12];
        g_behind.px = 1 + turn % BH_MOST;
        room(g_behind.px <= 7 && turn & 1 ? 2 : 4, turn % 3 ? from_to(-500, 500) : 0, turn % 3 ? from_to(-300, 300) : 0);
        memset(is, 0, sizeof is);
        for (int i = 0; i < 12; i++) {                      /* before the large one: what that leaves behind would hide a fault */
            each[i] = in_field(i);
            each[i].r = 0;
            g_behind.n = 1;
            g_behind.rect[0] = each[i];
            bh_blur(&g_behind);
            for (int y = 0; y < H; y++) bh_lay(&g_behind, is + y * W, y);
        }
        g_behind.rect[0] = (bh_rect){ 0, 0, W, H, 0 };
        bh_blur(&g_behind);
        memset(should, 0, sizeof should);
        for (int y = 0; y < H; y++) bh_lay(&g_behind, should + y * W, y);
        for (int at = 0; at < W * H; at++) {
            const int f = at / W / 360 * 4 + at % W / 480;
            const bh_part k = bh_seen(&each[f]);
            if (at % W < k.x0 || at % W >= k.x1 || at / W < k.y0 || at / W >= k.y1) should[at] = 0;       /* and nothing beside it */
        }
        if (differ("a button alone", turn, is, should, 0, H)) return 1;
        add(is, W * H);
    }
    return 0;
}

/* A small picture that is nowhere near the screen is none */
static int far_off(void) {
    static bh_small s = { .magic = BH_MAGIC, .at = 1000, .cell = BH_COARSE, .cols = BH_W / BH_COARSE };
    static const struct { int x, y, good; } AT[] = { { 0, 0, 1 }, { 1 - W, 1 - H, 1 }, { W - 1, H - 1, 1 }, { W, 0, 0 }, { -W, 0, 0 }, { 0, H, 0 }, { 0, -H, 0 }, { 1 << 30, 0, 0 }, { 0, INT_MIN, 0 } };
    for (size_t i = 0; i < sizeof AT / sizeof *AT; i++) {
        s.seq += 2;
        s.x = AT[i].x;
        s.y = AT[i].y;
        if (bh_take(&g_behind, &s, 1000) != AT[i].good) { printf("a small picture at %d,%d: %s\n", s.x, s.y, AT[i].good ? "refused" : "taken"); return 1; }
    }
    return 0;
}

static void *gives_back(void *i) {
    usleep(4000);
    pthread_mutex_lock(&g_mu);
    g_frame[*(int *)i].busy = 0;
    pthread_cond_signal(&g_freed);
    pthread_mutex_unlock(&g_mu);
    return NULL;
}
/* The display has both: until it gives one back, and not for ever. With another clock than the condition's it is no wait, or one without end */
static int waits(void) {
    int one = 1;
    pthread_t t;
    g_frame[0].busy = g_frame[1].busy = 1;
    const int64_t began = now_ms();
    const int none = take_free();
    const int64_t took = now_ms() - began;
    if (none != -1 || took < FREE_MS - 2) { printf("both are away: %d after %lld ms\n", none, (long long)took); return 1; }
    for (int turn = 0; turn < 40; turn++) {                 /* a busy computer may be late, but not each time */
        g_frame[0].busy = g_frame[1].busy = 1;
        if (pthread_create(&t, NULL, gives_back, &one)) return 1;
        const int got = take_free();
        pthread_join(t, NULL);
        if (got == 1) return 0;
    }
    puts("one came back, and nobody took it");
    return 1;
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    const int turns = atoi(argv[2]);
    alarm(240);
    srand(7);
    g_page.fd = open(argv[1], O_RDONLY);
    for (int i = 0; i < FRAMES; i++) if (!(g_frame[i].px = calloc(1, SIZE))) return 2;
    if (g_page.fd < 0 || freed_begins()) return 2;
    if (waits() || far_off() || pages(turns, 0, H) || pages(turns / 8, 300, 420) || alone(turns / 16)) return 1;
    printf("%016llx\n", (unsigned long long)g_sum);
    return 0;
}
