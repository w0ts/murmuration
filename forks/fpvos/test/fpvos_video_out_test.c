/*
 * fpvos_video_out_test.c — the video starts anew while the screen goes on: the decoders in a program of their own (this one, started again), and
 * within this one, against test/duml_stub.c.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <dlfcn.h>
#include <pthread.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "video_dec.h"
#include "video_out.h"

static unsigned (*shown)(int *, int *, int *, int *, int *, int *, int *);

static uint64_t now_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u;
}

/* A keyframe as far as fpvos_hevc_size() reads it, in this colour */
static size_t au(uint8_t *out, uint32_t w, uint32_t h, uint8_t colour) {
    uint8_t rbsp[64] = { 0x01, 0x01, 0x60 }; /* and a profile of other zeros */
    size_t bit = 8u * 13u;
    const uint32_t v[] = { 0, 1, w, h };
    rbsp[12] = 93;
    for (int i = 0; i < 4; i++) {
        unsigned n = 0;
        while ((v[i] + 1u) >> (n + 1u)) n++;
        for (int k = (int)(2u * n); k >= 0; k--, bit++)
            if (k <= (int)n && (v[i] + 1u) >> k & 1u) rbsp[bit / 8u] |= (uint8_t)(0x80u >> bit % 8u);
    }
    static const uint8_t head[] = { 0, 0, 1, 0x42, 0x01 };
    size_t n = sizeof head;
    memcpy(out, head, n);
    unsigned zeros = 0;
    for (size_t i = 0; i < sizeof rbsp; i++) {
        if (zeros >= 2u && rbsp[i] <= 3u) out[n++] = 3, zeros = 0;
        zeros = rbsp[i] ? 0u : zeros + 1u;
        out[n++] = rbsp[i];
    }
    out[n++] = 0x80;
    out[n++] = colour;
    return n;
}

static void whole_one(fpvos_video_out *v, int w, int h, uint8_t colour) {
    uint8_t a[256];
    const size_t n = au(a, (uint32_t)w, (uint32_t)h, colour);
    assert(fpvos_video_submit_au(v, a, n, now_us()) == 0);
    usleep(12000);
}

static void whole(fpvos_video_out *v, int w, int h, int pictures, uint8_t colour) {
    uint8_t a[256];
    for (int i = 0; i < pictures; i++) whole_one(v, w, h, (uint8_t)(colour + i % 2));
    const size_t n = au(a, (uint32_t)w, (uint32_t)h, colour);
    assert(fpvos_video_submit_au(v, a, n, now_us()) == 0);
    usleep(60000);
}

/* Each in a colour of its own: a buffer written to too soon shows */
static void colours(fpvos_video_out *v, int w, int h, int pictures, uint8_t first) {
    for (int i = 0; i < pictures; i++) whole_one(v, w, h, (uint8_t)(first + i));
    usleep(60000);
}

static void strips(fpvos_video_out *v, int count, int w, int h, unsigned overlap, int pictures, uint8_t colour) {
    uint8_t a[256];
    for (int i = 0; i < pictures; i++) {
        const uint64_t t = now_us();
        for (int k = 0; k < count; k++) {
            const int rows = h / count + (int)overlap * ((k > 0) + (k + 1 < count));
            const size_t n = au(a, (uint32_t)w, (uint32_t)rows, (uint8_t)(colour + k));
            assert(fpvos_video_submit_strip(v, (unsigned)k, overlap, a, n, t) == 0);
        }
        usleep(12000);
    }
    usleep(60000);
}

static void on_panel(int w, int h, int top, int bottom) {
    int is[7] = { 0 };
    (void)shown(&is[0], &is[1], &is[2], &is[3], &is[4], &is[5], &is[6]);
    if (is[0] != w || is[1] != h || is[4] != top || is[5] != bottom || is[2] != (1920 - w) / 2 || is[3] != (1080 - h) / 2 || is[6])
        printf("shown: %dx%d at %d,%d, colours %d and %d, torn %d; wanted %dx%d, %d and %d\n", is[0], is[1], is[2], is[3], is[4], is[5], is[6], w, h, top, bottom);
    assert(is[0] == w && is[1] == h && is[4] == top && is[5] == bottom);
    assert(is[2] == (1920 - w) / 2 && is[3] == (1080 - h) / 2 && !is[6]);
}

static void *again(void *arg) { /* as the receiver does it: from a thread that stays */
    fpvos_video_out *v = arg;
    whole(v, 1920, 1080, 20, 10);
    on_panel(1920, 1080, 10, 10);

    assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1280, 720, 0) == 0);
    usleep(50000);
    on_panel(1920, 1080, 10, 10); /* the last picture stays */
    colours(v, 1280, 720, 60, 110);
    on_panel(1920, 1080, 169, 169); /* enlarged */
    whole(v, 1280, 720, 20, 20);
    on_panel(1920, 1080, 20, 20);

    assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1408, 1056, 0) == 0);
    on_panel(1920, 1080, 20, 20); /* and where it is */
    whole(v, 1408, 1056, 20, 30);
    on_panel(1408, 1056, 30, 30);

    for (int n = 2; n <= FPVOS_STRIPS_MAX; n++) {
        assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1920, 1080, n) == 0);
        on_panel(n == 2 ? 1408 : 1920, n == 2 ? 1056 : 1080, 30 + 10 * (n - 2), n == 2 ? 30 : 30 + 10 * (n - 2) + n - 2);
        strips(v, n, 1920, 1080, 16, 20, (uint8_t)(40 + 10 * (n - 2)));
        assert(!fpvos_video_strips_failed(v) && fpvos_video_strips_joined(v) >= 15u);
        on_panel(1920, 1080, 40 + 10 * (n - 2), 40 + 10 * (n - 2) + n - 1);
    }

    /* Strips wanted, whole pictures come */
    assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1280, 720, 2) == 0 && !fpvos_video_strips_joined(v));
    whole(v, 1280, 720, 5, 70);
    on_panel(1920, 1080, 70, 70);

    /* The decoder crashes */
    uint8_t a[256];
    size_t n = au(a, 1280, 720, 255);
    assert(!fpvos_video_decoder_failed(v));
    assert(fpvos_video_submit_au(v, a, n, now_us()) == 0);
    for (int i = 0; i < 100 && !fpvos_video_decoder_failed(v); i++) usleep(10000);
    assert(fpvos_video_decoder_failed(v));
    n = au(a, 1280, 720, 1);
    for (int i = 0; i < 10; i++) (void)fpvos_video_submit_au(v, a, n, now_us()); /* does not hang */
    on_panel(1920, 1080, 70, 70);
    assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1920, 1080, 0) == 0 && !fpvos_video_decoder_failed(v));
    whole(v, 1920, 1080, 5, 80);
    on_panel(1920, 1080, 80, 80);

    /* Many times over, with no picture between or some */
    for (int i = 0; i < 12; i++) {
        assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1920, 1080, i % 3 == 2 ? 2 : 0) == 0);
        if (i % 3 == 0) whole(v, 1920, 1080, 3, (uint8_t)(90 + i));
        if (i % 3 == 2) strips(v, 2, 1920, 1080, 16, 3, (uint8_t)(90 + i));
    }
    on_panel(1920, 1080, 101, 102);
    return NULL;
}

/* The picture somewhere else than the middle, or of another size */
static void on_panel_at(int w, int h, int x, int y, int colour) {
    int is[7] = { 0 };
    for (int i = 0; i < 100; i++) {
        (void)shown(&is[0], &is[1], &is[2], &is[3], &is[4], &is[5], &is[6]);
        if (is[0] == w && is[1] == h && is[2] == x && is[3] == y && is[4] == colour) break;
        usleep(10000);
    }
    assert(is[0] == w && is[1] == h && is[2] == x && is[3] == y && is[4] == colour && !is[6]);
}

/* What a HUD of our own uses: the layer over the video, Picture Size and the picture in a box */
static void *layers(void *arg) {
    fpvos_video_out *v = arg;
    static uint32_t argb[1920 * 1080];
    unsigned (*over)(void);
    void *s = dlsym(dlopen("libduml_hal.so", RTLD_NOW), "stub_over");
    assert(s);
    memcpy(&over, &s, sizeof s);
    assert(fpvos_video_overlay_show(v, argb) != 0); /* no layer yet */
    assert(fpvos_video_overlay_open(v) == 0 && fpvos_video_overlay_show(v, argb) == 0 && over() == 1u);
    whole(v, 1920, 1080, 10, 10);
    on_panel_at(1536, 864, 192, 108, 10); /* 80 percent */
    assert(fpvos_video_slot(v, 1, 100, 200));
    whole(v, 1920, 1080, 10, 11);
    on_panel_at(FPVOS_SLOT_W, FPVOS_SLOT_H, 100, 200, 11);
    assert(fpvos_video_slot(v, 0, 0, 0));
    whole(v, 1920, 1080, 10, 12);
    on_panel_at(1536, 864, 192, 108, 12);
    double camera_hz = 0, camera_s = 0, screen_hz = 0, screen_s = 0;
    fpvos_video_rates(v, &camera_hz, &camera_s, &screen_hz, &screen_s);
    fpvos_video_claim_keys(v, FPVOS_KEYS_MENU); /* with no lease: nothing */
    return NULL;
}

/* Opened without a video mode, as 1920x1080: the pictures' own size is in the stream */
static void *other_size(void *arg) {
    fpvos_video_out *v = arg;
    static const int size[][4] = { { 1280, 720, 1920, 1080 }, { 960, 720, 1440, 1080 }, { 1408, 1056, 1408, 1056 }, { 1152, 864, 1440, 1080 }, { 1920, 1080, 1920, 1080 } };
    for (int i = 0; i < 10; i++) {
        const int *s = size[i % 5];
        whole(v, s[0], s[1], 10, (uint8_t)(10 + 10 * i));
        on_panel(s[2], s[3], 10 + 10 * i, 10 + 10 * i);
    }
    uint8_t a[256]; /* no camera's size, damage: the decoder stays */
    const size_t n = au(a, 1000, 720, 120);
    assert(fpvos_video_submit_au(v, a, n, now_us()) == 0);
    whole(v, 1920, 1080, 5, 130);
    on_panel(1920, 1080, 130, 130);
    return NULL;
}

/* A home screen with a panel open all the time: `<this> panel`. All else has to go as without it */
static char g_root[] = "/tmp/fpvos_panel_XXXXXX";
static int g_quit;
static void *asks(void *arg) {
    char path[60], next[70];
    snprintf(path, sizeof path, "%s/radio/behind", g_root);
    snprintf(next, sizeof next, "%s.new", path);
    while (!__atomic_load_n(&g_quit, __ATOMIC_RELAXED)) {
        FILE *f = fopen(next, "w");
        assert(f && fprintf(f, "level=2\npx=30\nx=34\ny=34\nw=1800\nh=1012\nr=28\nat=%lld\n", (long long)(now_us() / 1000u)) > 0 && fclose(f) == 0 && rename(next, path) == 0);
        fpvos_video_panel(arg, g_root, 0);
        usleep(20000);
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc > 4 && !strcmp(argv[1], "decoder")) return video_dec_main(atoi(argv[2]), atoi(argv[3]), atoi(argv[4]));
    char dir[] = "/tmp/fpvos_video_out_XXXXXX", path[64];
    assert(mkdtemp(dir));
    snprintf(path, sizeof path, "%s/lock", dir);
    setenv("STUB_LOCK", path, 1);
    snprintf(path, sizeof path, "%s/bad", dir);
    setenv("STUB_BAD", path, 1);
    const int here = argc > 1 && !strcmp(argv[1], "here");
    if (here) setenv(VIDEO_DEC_ENV, "here", 1);

    fpvos_video_out *v = fpvos_video_open(FPVOS_CODEC_HEVC, 1920, 1080, 0, 0);
    assert(v);
    void *s = dlsym(dlopen("libduml_hal.so", RTLD_NOW), "stub_shown");
    assert(s);
    memcpy(&shown, &s, sizeof s);
    if (here) { /* it goes on as it is, and says that it cannot start anew */
        whole(v, 1920, 1080, 10, 10);
        on_panel(1920, 1080, 10, 10);
        assert(fpvos_video_again(v, FPVOS_CODEC_HEVC, 1280, 720, 0) != 0);
        whole(v, 1920, 1080, 10, 12);
        on_panel(1920, 1080, 12, 12);
        fpvos_video_close(v);
    } else {
        pthread_t t, home;
        const int panel = argc > 1 && !strcmp(argv[1], "panel");
        char radio[60];
        assert(!panel || mkdtemp(g_root));
        snprintf(radio, sizeof radio, "%s/radio", g_root);
        assert(!panel || (mkdir(radio, 0755) == 0 && pthread_create(&home, NULL, asks, v) == 0));
        assert(pthread_create(&t, NULL, again, v) == 0 && pthread_join(t, NULL) == 0);
        if (panel) {
            __atomic_store_n(&g_quit, 1, __ATOMIC_RELAXED);
            pthread_join(home, NULL);
            snprintf(radio, sizeof radio, "%s/radio/behind", g_root);
            unlink(radio);
            snprintf(radio, sizeof radio, "%s/radio", g_root);
            rmdir(radio);
            rmdir(g_root);
        }
        fpvos_video_close(v);
        assert(waitpid(-1, NULL, 0) < 0); /* nothing is left behind */
        v = fpvos_video_open(FPVOS_CODEC_HEVC, 1920, 1080, 0, 0);
        assert(v);
        assert(pthread_create(&t, NULL, other_size, v) == 0);
        while (pthread_tryjoin_np(t, NULL) != 0) { /* the receiver would start the video anew once more */
            for (int i = 0; i < 1000; i++) assert(!fpvos_video_decoder_failed(v));
            sched_yield();
        }
        fpvos_video_close(v);
        assert(waitpid(-1, NULL, 0) < 0);
        fpvos_video_with_box(1);
        fpvos_video_picture_size(80);
        v = fpvos_video_open(FPVOS_CODEC_HEVC, 1920, 1080, 0, 0);
        assert(v);
        assert(pthread_create(&t, NULL, layers, v) == 0 && pthread_join(t, NULL) == 0);
        fpvos_video_close(v);
    }
    assert(access(path, F_OK) != 0);
    snprintf(path, sizeof path, "%s/lock", dir);
    unlink(path);
    rmdir(dir);
    printf("fpvos_video_out_test%s: ok\n", here ? " (here)" : "");
    return 0;
}
