/*
 * fpvos_lend_test.c — the screen given to another program and taken again (fpvos_video_lend), against test/duml_stub.c, whose plane belongs to one at
 * a time. The panel's timing is this test's own, and so is core.display's answer to the GUI lease.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include "../service/video_out.c"
#undef NDEBUG
#include <assert.h>

/* ---- the panel ---- */
static atomic_int g_timing, g_stuck; /* 1: a timing of ours; it cannot be taken back */
int panel_out_open(panel_out *p, void *hal, void *disp) { (void)hal; (void)disp; p->guard = -1; return 0; }
int panel_out_align(panel_out *p, int h, int v, double at, double *refresh) {
    (void)at;
    p->h = h, p->v = v;
    atomic_store(&g_timing, 1);
    *refresh = (double)mono_us();
    return 0;
}
int panel_out_is_ours(const panel_out *p) { (void)p; return 1; }
void panel_out_again(panel_out *p) { (void)p; }
int panel_out_restore(panel_out *p) {
    if (p->h && atomic_load(&g_stuck)) return -1;
    p->h = p->v = 0;
    atomic_store(&g_timing, 0);
    return 0;
}
int panel_out_reset(void *hal, void *disp) { (void)hal; (void)disp; return 0; }

/* What some good seconds of pictures bring about (fpvos_panel.h, with a test of its own) */
#define FPS 90
static void lock_wanted(fpvos_video_out *v) {
    pthread_mutex_lock(&v->mu);
    assert(v->follow);
    v->pace.at = (double)mono_us();
    v->pace.want = 1;
    pthread_mutex_unlock(&v->mu);
    for (int i = 0; i < 200 && !atomic_load(&g_timing); i++) usleep(10000);
    assert(atomic_load(&g_timing));
}

/* ---- core.display ---- */
static char g_hide[200], g_hidden[200];
static atomic_int g_quit;
static void *display(void *arg) {
    (void)arg;
    while (!atomic_load(&g_quit)) {
        const int fd = open(g_hide, O_RDONLY | O_CLOEXEC);
        const int held = fd >= 0 && flock(fd, LOCK_SH | LOCK_NB) != 0;
        if (fd >= 0) close(fd);
        const int ack = held ? open(g_hidden, O_WRONLY | O_CREAT | O_CLOEXEC, 0644) : -1;
        if (ack >= 0) close(ack);
        if (!held) (void)unlink(g_hidden);
        usleep(2000);
    }
    return NULL;
}
static int lease_is_free(void) {
    const int fd = open(g_hide, O_RDWR | O_CREAT | O_CLOEXEC, 0644), r = flock(fd, LOCK_EX | LOCK_NB);
    close(fd);
    return r == 0;
}
static int lease_says(const char *what) {
    char text[LEASE_LEN + 1] = "";
    FILE *f = fopen(g_hide, "r");
    assert(f && fgets(text, sizeof text, f) && fclose(f) == 0);
    return strstr(text, what) != NULL;
}

/* ---- pictures ---- */
static unsigned (*shown)(int *, int *, int *, int *, int *, int *, int *);
static int (*player)(int), (*wrong)(void);
static size_t au(uint8_t *out, uint8_t colour) { /* the stand-in reads no more of it */
    static const uint8_t head[] = { 0, 0, 1, 0x26, 0x01, 0x80 };
    memcpy(out, head, sizeof head);
    out[sizeof head] = colour;
    return sizeof head + 1u;
}
static void feed(fpvos_video_out *v, int n, uint8_t colour) {
    uint8_t a[16];
    for (int i = 0; i < n; i++) {
        const size_t len = au(a, colour);
        assert(fpvos_video_submit_au(v, a, len, mono_us()) == 0);
        usleep(12000);
    }
}
/* A keyframe as far as fpvos_hevc_size() reads it */
static void feed_key(fpvos_video_out *v, uint32_t w, uint32_t h, uint8_t colour) {
    uint8_t rbsp[64] = { 0x01, 0x01, 0x60 }, a[128] = { 0, 0, 1, 0x42, 0x01 };
    size_t bit = 8u * 13u, n = 5;
    const uint32_t say[] = { 0, 1, w, h };
    rbsp[12] = 93;
    for (int i = 0; i < 4; i++) {
        unsigned z = 0;
        while ((say[i] + 1u) >> (z + 1u)) z++;
        for (int k = (int)(2u * z); k >= 0; k--, bit++)
            if (k <= (int)z && (say[i] + 1u) >> k & 1u) rbsp[bit / 8u] |= (uint8_t)(0x80u >> bit % 8u);
    }
    unsigned zeros = 0;
    for (size_t i = 0; i < sizeof rbsp; i++) {
        if (zeros >= 2u && rbsp[i] <= 3u) a[n++] = 3, zeros = 0;
        zeros = rbsp[i] ? 0u : zeros + 1u;
        a[n++] = rbsp[i];
    }
    a[n++] = 0x80;
    a[n++] = colour;
    assert(fpvos_video_submit_au(v, a, n, mono_us()) == 0);
}
static unsigned on_panel(int w, int h, int colour) {
    int is[7] = { 0 };
    unsigned n = 0;
    for (int i = 0; i < 100; i++) {
        n = shown(&is[0], &is[1], &is[2], &is[3], &is[4], &is[5], &is[6]);
        if (is[0] == w && is[1] == h && is[4] == colour) break;
        usleep(10000);
    }
    assert(is[0] == w && is[1] == h && is[2] == (1920 - w) / 2 && is[3] == (1080 - h) / 2 && is[4] == colour && is[5] == colour && !is[6]);
    assert(!wrong());
    return n;
}
static unsigned frames(void) { int is[7]; return shown(&is[0], &is[1], &is[2], &is[3], &is[4], &is[5], &is[6]); }

static void round_trip(fpvos_video_out *v, int keep, uint8_t colour) {
    int w = v->show_w, h = v->show_h;
    feed(v, 4, colour);
    (void)on_panel(w, h, colour);
    assert(!player(1)); /* not before it is given */
    assert(fpvos_video_lend(v, keep) == 0);
    assert(lease_is_free() == !keep);
    assert(player(1));
    const unsigned n = frames();
    void *late = make_shown(v, 1920, 1080); /* from the 2D engine, say */
    assert(late);
    show_picture(v, late, 1u, mono_us());
    usleep(30000);
    assert(frames() == n && !wrong());
    assert(fpvos_video_take(v) != 0); /* the other one still has it */
    assert(!lease_is_free());         /* but nobody new begins */
    assert(player(0) && fpvos_video_take(v) == 0 && fpvos_video_take(v) == 0);
    feed(v, 20, (uint8_t)(colour + 1)); /* more than there are buffers: none was lost */
    (void)on_panel(w, h, colour + 1);
}

static void *run(void *arg) {
    fpvos_video_out *v = arg;
    fpvos_video_show_ui(v, FPVOS_UI_SHOWN);
    assert(lease_says("alpha=255"));
    for (int i = 0; i < 6; i++) round_trip(v, i & 1, (uint8_t)(10 + 2 * i));

    /* what the UI is to be like meanwhile holds afterwards */
    assert(fpvos_video_lend(v, 0) == 0);
    fpvos_video_show_ui(v, FPVOS_UI_HIDDEN);
    fpvos_video_claim_keys(v, FPVOS_KEYS_OK);
    assert(fpvos_video_take(v) == 0 && lease_says("alpha=000 keys="));
    fpvos_video_show_ui(v, FPVOS_UI_SHOWN);
    fpvos_video_claim_keys(v, FPVOS_KEYS_NONE);

    /* buttons for another program, beside our own, and while the lease is away */
    char want[40];
    fpvos_video_others_keys(v, FPVOS_OTHERS_BARS);
    snprintf(want, sizeof want, "alpha=255 keys=%d,%d,%d ", TG_KEY_UP_CODE, TG_KEY_DOWN_CODE, TG_KEY_RIGHT_CODE);
    assert(lease_says(want));
    fpvos_video_claim_keys(v, FPVOS_KEYS_OK);
    snprintf(want, sizeof want, "alpha=255 keys=%d,%d,%d,%d,%d ", TG_KEY_OK_CODE, TG_KEY_BACK_CODE, TG_KEY_UP_CODE, TG_KEY_DOWN_CODE, TG_KEY_RIGHT_CODE);
    assert(lease_says(want));
    fpvos_video_claim_keys(v, FPVOS_KEYS_NONE);
    assert(fpvos_video_lend(v, 0) == 0);
    fpvos_video_others_keys(v, FPVOS_OTHERS_BACK);
    assert(fpvos_video_take(v) == 0);
    snprintf(want, sizeof want, "alpha=255 keys=%d ", TG_KEY_BACK_CODE);
    assert(lease_says(want));
    fpvos_video_others_keys(v, 0);
    assert(!lease_says("keys="));

    /* a picture that is decoded, or waits, as the screen goes: it is not shown, and not lost */
    for (int i = 0; i < 20; i++) {
        uint8_t a[16];
        const size_t len = au(a, 30);
        for (int k = 0; k < 3; k++) assert(fpvos_video_submit_au(v, a, len, mono_us()) == 0);
        assert(fpvos_video_lend(v, 1) == 0 && !strm_busy_any(v));
        assert(player(1) && player(0));
        assert(fpvos_video_take(v) == 0);
    }
    feed(v, 20, 31);
    (void)on_panel(1920, 1080, 31);

    /* the panel gets its own timing first, and follows the camera again afterwards */
    assert(fpvos_video_follow(v, FPS) == 0);
    lock_wanted(v);
    assert(fpvos_video_lend(v, 0) == 0 && !atomic_load(&g_timing) && !v->follow);
    usleep(50000);
    assert(!atomic_load(&g_timing) && fpvos_video_take(v) == 0 && v->follow);
    lock_wanted(v);
    assert(fpvos_video_lend(v, 0) == 0 && fpvos_video_follow(v, 0) != 0); /* another rate meanwhile, none to follow */
    assert(!v->follow && fpvos_video_take(v) == 0 && !v->follow);
    assert(fpvos_video_follow(v, FPS) == 0);
    lock_wanted(v);
    atomic_store(&g_stuck, 1); /* it keeps our timing: the other program would show at a wrong rate */
    assert(fpvos_video_lend(v, 0) != 0 && !player(1) && !lease_is_free());
    atomic_store(&g_stuck, 0);
    feed(v, 5, 32);
    (void)on_panel(1920, 1080, 32);
    (void)fpvos_video_follow(v, 0);

    /* enlarged, and the video anew just before and just after */
    assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1280, 720, 0) == 0);
    assert(fpvos_video_lend(v, 1) == 0 && fpvos_video_take(v) == 0);
    for (int i = 0; i < 4; i++) round_trip(v, i & 1, (uint8_t)(40 + 2 * i));
    assert(fpvos_video_lend(v, 1) == 0 && fpvos_video_take(v) == 0);
    assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1920, 1080, 0) == 0);
    round_trip(v, 1, 50);

    /* the pictures have another size than before as the screen comes back (size_follow()) */
    assert(fpvos_video_lend(v, 1) == 0 && fpvos_video_take(v) == 0);
    feed_key(v, 1280, 720, 60);
    feed(v, 5, 60);
    (void)on_panel(1920, 1080, 60);
    round_trip(v, 1, 61);
    assert(fpvos_video_lend(v, 0) == 0 && fpvos_video_take(v) == 0);
    feed_key(v, 960, 720, 64);
    feed(v, 5, 64);
    (void)on_panel(1440, 1080, 64);
    feed_key(v, 1920, 1080, 66);
    round_trip(v, 1, 67);

    /* our own layer is open: the screen stays */
    assert(fpvos_video_overlay_open(v) == 0 && fpvos_video_lend(v, 1) != 0 && !player(1));
    return NULL;
}

int main(int argc, char **argv) {
    if (argc > 4 && !strcmp(argv[1], "decoder")) return video_dec_main(atoi(argv[2]), atoi(argv[3]), atoi(argv[4]));
    char dir[] = "/tmp/fpvos_lend_XXXXXX", path[64];
    assert(mkdtemp(dir) && setenv("TG_RUN_ROOT", dir, 1) == 0);
    snprintf(path, sizeof path, "%s/lock", dir);
    setenv("STUB_LOCK", path, 1);
    snprintf(path, sizeof path, "%s/bad", dir);
    setenv("STUB_BAD", path, 1);
    snprintf(g_hide, sizeof g_hide, "%s/" TG_FILE_GUI_HIDE, dir);
    snprintf(g_hidden, sizeof g_hidden, "%s/" TG_FILE_GUI_HIDDEN, dir);
    char *slash = strrchr(g_hide, '/');
    *slash = 0;
    (void)mkdir(g_hide, 0755);
    *slash = '/';
    pthread_t core, t;
    assert(pthread_create(&core, NULL, display, NULL) == 0);
    /* the lease ahead of the video: Back is kept from DJI's UI while its camera view closes, and it is never given up in between */
    char line[80] = "";
    assert(fpvos_video_lease(FPVOS_OTHERS_BACK) == 0);
    const int look = open(g_hide, O_RDONLY);
    assert(look >= 0 && flock(look, LOCK_SH | LOCK_NB) != 0 && pread(look, line, sizeof line - 1u, 0) > 0);
    char back[16];
    snprintf(back, sizeof back, "keys=%d ", TG_KEY_BACK_CODE);
    assert(strstr(line, "alpha=000") && strstr(line, back));
    fpvos_video_out *v = fpvos_video_open(FPVOS_CODEC_HEVC, 1920, 1080, 1, 0);
    assert(v && flock(look, LOCK_SH | LOCK_NB) != 0 && pread(look, line, sizeof line - 1u, 0) > 0 && !strstr(line, "keys="));
    struct stat was, is;
    assert(fstat(look, &was) == 0 && stat(g_hide, &is) == 0 && was.st_ino == is.st_ino && close(look) == 0);
    void *hal = dlopen("libduml_hal.so", RTLD_NOW), *s[3] = { dlsym(hal, "stub_shown"), dlsym(hal, "stub_player"), dlsym(hal, "stub_wrong") };
    assert(s[0] && s[1] && s[2]);
    memcpy(&shown, &s[0], sizeof shown), memcpy(&player, &s[1], sizeof player), memcpy(&wrong, &s[2], sizeof wrong);
    assert(pthread_create(&t, NULL, run, v) == 0 && pthread_join(t, NULL) == 0);
    fpvos_video_close(v);
    assert(!wrong() && player(1) && player(0));

    v = fpvos_video_open(FPVOS_CODEC_HEVC, 1920, 1080, 1, 0); /* it ends while the screen is away */
    assert(v && fpvos_video_lend(v, 0) == 0 && player(1));
    fpvos_video_close(v);
    assert(!wrong() && player(0) && access(path, F_OK) != 0);
    assert(fpvos_video_lease(0) == 0 && access(g_hide, F_OK) == 0); /* no video came */
    fpvos_video_lease_end();
    fpvos_video_lease_end();
    assert(access(g_hide, F_OK) != 0);
    atomic_store(&g_quit, 1);
    assert(pthread_join(core, NULL) == 0);
    printf("fpvos_lend_test: ok\n");
    return 0;
}
