/* screen.c's way back to DJI's timing, with a pretended display: what a picture that was killed, or DJI's liveview, can leave. */
#include "../view/screen.c"
#include "../view/camera.h"

void quickkey_start(void) {}
void quickkey_stop(void) {}

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d %s\n", __func__, __LINE__, #c); fails++; } } while (0)

static uint32_t now[T_WORDS], g_mode;
static int sets, on, stuck, dark;       /* dark: so many times the panel does not light up */
static const uint32_t PAL[T_WORDS] = { TG_PANEL_PAL_KHZ, 1920, 1996, 1998, TG_PANEL_PAL_H, 0, 1080, 1100, 1102, TG_PANEL_PAL_V, 0, 0, 0 };
static int get(void *d, void *w) { (void)d; memcpy(w, now, sizeof now); return 0; }
static int output(void *d, uint8_t o) { (void)d; if (o && dark) { dark--; return -1; } on = o; return 0; }
static int mode(void *d, void *w) { (void)d; *(uint32_t *)w = g_mode; return 0; }
static int set(void *d, void *w) {
    (void)d;
    sets++;
    if (stuck) return -1;
    g_mode = *(uint32_t *)w;
    if (TG_PANEL_FIXED) memcpy(now, g_mode == TG_PANEL_PAL_MODE ? PAL : NTSC, sizeof now);
    return 0;
}
static int timings;
static int timing(void *d, void *w) { (void)d; (void)w; timings++; return 0; }
static void from(const uint32_t *w, uint32_t m) { memcpy(now, w, sizeof now); g_mode = m; sets = 0; on = 1; timing_open(); }

/* DJI's camera view: the plane goes and comes back */
static int planes, pushes, busy_plane;
static int asked, stays;
static int acquire(void *d, uint8_t t, int8_t *p) { (void)d; (void)t; asked++; if (busy_plane || planes) return -1; planes = 1; *p = VIDEO0; return 0; }
static int release(void *d, int8_t p) { (void)d; CHECK(p == VIDEO0 && planes); if (stays) return -1; planes = 0; return 0; }
static int push(void *d, int8_t p, void *f) { (void)d; (void)f; CHECK(p == VIDEO0 && planes); pushes++; return 0; }
static int blend(void *d, int8_t p, void *b) { (void)d; (void)p; (void)b; return 0; }
static int cycle(void *d, int8_t p, pop_cb_t cb, void *u) { (void)d; (void)p; (void)cb; (void)u; return 0; }
static int sync_mem(void *m, uint32_t f) { (void)m; (void)f; return 0; }
static int vsync(void *d) { (void)d; return 0; }
/* At the start: the plane is busy, then DJI's camera view opens, then it is closed */
static int looks, asked_lent;
static int waits(void) {
    looks++;
    if (looks == 2) asked_lent = asked;
    if (looks >= 2 && looks <= 5) { CHECK(asked == asked_lent); return SCREEN_LENT; }
    if (looks > 5) busy_plane = 0;
    return 1;
}
static int never(void) { return 0; }
/* It never closes: the wait ends by itself. Every look is 50 ms later */
static long long clock_ms, since;
static int stays_open(void) { clock_ms += 50; return camera_covers(&since, 1, clock_ms) ? 0 : SCREEN_LENT; }
static void covered(void) {
    since = 0;
    CHECK(!camera_covers(&since, 1, 1000) && !camera_covers(&since, 1, 1000 + CAMERA_WAIT_MS - 1) && camera_covers(&since, 1, 1000 + CAMERA_WAIT_MS));
    CHECK(!camera_covers(&since, 0, 90000) && !camera_covers(&since, 1, 90050));        /* closed and opened again: from the beginning */
}
static void camera(void) {
    static uint8_t fb[BUFS][FRM_SIZE];
    char line[LEASE_LINE + 1] = "", keys[16];
    H.aquire_plane = acquire; H.release_plane = release; H.push_frame = push; H.blending_set = blend; H.on_frame_cycle = cycle;
    H.mem_sync = sync_mem; H.wait_sync = vsync;
    for (int i = 0; i < BUFS; i++) { S.buf[i].fb = fb[i]; S.buf[i].state = FREE; }
    stuck = dark = 0;
    from(NTSC, TG_PANEL_OWN_MODE);
    FILE *f = tmpfile();
    CHECK(f != NULL);
    S.lease = f ? fileno(f) : -1;
    snprintf(keys, sizeof keys, "keys=%d,", TG_KEY_BACK_CODE);
    S.plane = -1;
    CHECK(screen_take() == 0 && S.plane == VIDEO0 && planes);
    screen_buf_t *b = screen_get();
    CHECK(b && screen_push(b) == 0 && pushes == 1 && screen_front() == b);
    CHECK(pread(S.lease, line, LEASE_LINE, 0) == LEASE_LINE && !strstr(line, keys));

    if (!TG_PANEL_FIXED) {              /* the panel does not take DJI's mode back: the screen stays ours */
        stuck = 1;
        CHECK(screen_give() == -1 && planes && S.plane == VIDEO0 && screen_front() == b);
        stuck = 0;
    }
    CHECK(screen_give() == 0 && !planes && S.plane == -1 && !screen_front() && screen_give() == 0);
    CHECK(pread(S.lease, line, LEASE_LINE, 0) == LEASE_LINE && strstr(line, keys) && line[LEASE_LINE - 1] == '\n');
    for (int i = 0; i < 3 * BUFS; i++) CHECK((b = screen_get()) && screen_push(b) == -1);      /* dropped, and no buffer lost */
    CHECK(pushes == 1);

    busy_plane = 1;
    CHECK(screen_take() == -1 && S.plane == -1);
    busy_plane = 0;
    CHECK(screen_take() == 0 && planes && S.h == TG_PANEL_H && S.v == TG_PANEL_V);
    CHECK(pread(S.lease, line, LEASE_LINE, 0) == LEASE_LINE && !strstr(line, keys));
    CHECK((b = screen_get()) && screen_push(b) == 0 && pushes == 2);
    stays = 1;
    CHECK(screen_give() == -2 && planes);       /* it does not go: never said to be away */
    stays = 0;

    planes = asked = 0; busy_plane = 1; S.plane = -1;
    CHECK(plane_wait(never) != 0 && S.plane == -1 && !asked);
    since = 0;
    clock_ms = 1000 + CAMERA_WAIT_MS - 200;     /* (its sleeps are real) */
    camera_covers(&since, 1, 1000);
    CHECK(plane_wait(stays_open) != 0 && S.plane == -1 && !asked && clock_ms == 1000 + CAMERA_WAIT_MS);
    CHECK(pread(S.lease, line, LEASE_LINE, 0) == LEASE_LINE && strstr(line, keys));
    CHECK(plane_wait(waits) == 0 && S.plane == VIDEO0 && looks == 6 && asked == 2);
    CHECK(pread(S.lease, line, LEASE_LINE, 0) == LEASE_LINE && !strstr(line, keys));
    if (f) fclose(f);
    S.lease = -1;
}

int main(void) {
    if (!freopen("/dev/null", "w", stderr)) return 1;
    H.timing_get = get; H.output = output; H.mode_get = mode; H.mode_set = set; H.timing_set = timing;
    from(NTSC, TG_PANEL_OWN_MODE);
    CHECK(!sets && on && S.h == TG_PANEL_H && S.v == TG_PANEL_V);
    if (TG_PANEL_FIXED) {
        from(PAL, TG_PANEL_PAL_MODE);                   /* killed in PAL */
        CHECK(sets == 1 && on && g_mode == TG_PANEL_OWN_MODE && S.h == TG_PANEL_H && S.v == TG_PANEL_V);
        uint32_t other[T_WORDS];                        /* a mode of DJI's liveview */
        memcpy(other, NTSC, sizeof other); other[T_H] = 2750;
        from(other, 2023);
        CHECK(sets == 1 && on && g_mode == TG_PANEL_OWN_MODE && S.h == TG_PANEL_H);
        dark = 7;
        from(PAL, TG_PANEL_PAL_MODE);                   /* it lights up late */
        CHECK(sets == 1 && on && S.h == TG_PANEL_H);
        dark = 1000;
        from(PAL, TG_PANEL_PAL_MODE);                   /* never: that is no success, whatever its timing says */
        CHECK(!on && S.h == 0);
        dark = 0;
        stuck = 1;
        from(PAL, TG_PANEL_PAL_MODE);                   /* the panel does not take it: lit, and whole fields only */
        CHECK(sets == 1 && on && S.h == 0 && screen_timing(&(int){ 0 }, &(int){ 0 }) == -1);
    }
    if (!TG_PANEL_FIXED) {
        CHECK(own_mode_back() == 0 && !sets);           /* one of DJI's: not touched */
        g_mode = 2026; CHECK(own_mode_back() == 0 && !sets && g_mode == 2026);
        g_mode = MODE_OWN;                              /* killed: the panel's default, and nothing else */
        CHECK(own_mode_back() == 0 && sets == 1 && g_mode == MODE_PANEL && !timings && on);
        g_mode = MODE_OWN; stuck = 1;                   /* it does not take it: that is said */
        CHECK(own_mode_back() == -1 && !timings);
    }
    camera();
    covered();
    puts(fails ? "FAILED" : "ok");
    return fails != 0;
}
