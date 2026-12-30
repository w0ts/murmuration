/*
 * fpvos_places_test.c: the note of where the pictures are (picture_places.h), as video_out.c writes it: for each kind of picture every
 * buffer that the display may be given is in it, also those that come later, and it is gone before the plane is.
 *
 * cc -O1 -g -std=gnu11 -Iinclude -Iservice -I<tinkerglass>/device/sdk -o t test/fpvos_places_test.c -lm -ldl -lpthread
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
static char g_stat[300], g_boot[300];
#define PLACES_STAT g_stat
#define PLACES_BOOT_ID g_boot
#include "../service/video_out.c"
#undef NDEBUG
#include <assert.h>

int panel_out_open(panel_out *p, void *hal, void *disp) { (void)hal; (void)disp; p->guard = -1; return -1; }
int panel_out_align(panel_out *p, int h, int v, double at, double *refresh) { (void)p; (void)h; (void)v; (void)at; *refresh = 0; return -1; }
int panel_out_is_ours(const panel_out *p) { (void)p; return 1; }
void panel_out_again(panel_out *p) { (void)p; }
int panel_out_restore(panel_out *p) { (void)p; return 0; }
int panel_out_reset(void *hal, void *disp) { (void)hal; (void)disp; return 0; }
int fpvos_enlarge_open(fpvos_enlarge *e, void *hal, int width) { (void)hal; (void)width; memset(e, 0, sizeof *e); return 0; }
int fpvos_enlarge_draw(fpvos_enlarge *e, void *to, uint32_t w, uint32_t h, void *from) { (void)e; (void)to; (void)w; (void)h; (void)from; return -1; }
int fpvos_enlarge_picture(fpvos_enlarge *e, void *to, void *from) { (void)e; (void)to; (void)from; return -1; }
int fpvos_enlarge_rows(fpvos_enlarge *e, void *to, void *from, int w, int from_y, int rows, int to_y) {
    (void)e; (void)to; (void)from; (void)w; (void)from_y; (void)rows; (void)to_y;
    return -1;
}

typedef struct { uint64_t at; uint32_t size; } mem_t;
static uint64_t g_next;
static int g_released_noted = -1, g_dev;
static char g_root[] = "/tmp/fpvos_places_XXXXXX", g_path[300];
static const char *note(void) {
    static char text[2048];
    return places_read(g_path, text, sizeof text) == 0 ? text : "";
}
static int f_alloc(void *ion, void **mem, uint32_t size, uint32_t a, uint32_t b, uint32_t c) {
    (void)ion; (void)a; (void)b; (void)c;
    mem_t *m = calloc(1, sizeof *m);
    *m = (mem_t){ 0x20000000u + g_next++ * 0x400000u, size };
    return (*mem = m) ? 0 : -1;
}
static int f_map(void *mem, void **va) { *va = mem; return 0; }
static int f_at(void *mem, uint64_t *at) { *at = ((mem_t *)mem)->at; return 0; }
static int f_size(void *mem, uint32_t *size) { *size = ((mem_t *)mem)->size; return 0; }
static int f_open(const char *name, void *c, void **out) { (void)name; (void)c; *out = &g_dev; return 0; }
static int f_start(void *d, void *c) { (void)d; (void)c; return 0; }
static int f_close(void *d) { (void)d; return 0; }
static int f_decstrm(void *d, void *r) { (void)d; (void)r; return 0; }
static int f_dopen(void *d, void **out, uint8_t v) { (void)v; *out = d; return 0; }
static int f_dclose(void *d, void **p) { (void)d; *p = NULL; return 0; }
static int f_acquire(void *d, uint8_t m, int8_t *p) { (void)d; (void)m; *p = PLANE_VIDEO0; return 0; }
static int f_release(void *d, int8_t p) { (void)d; (void)p; g_released_noted = *note() != 0; return 0; }
static int f_pop(void *d, int8_t p, disp_pop_cb cb, void *u) { (void)d; (void)p; (void)cb; (void)u; return 0; }
static int f_push(void *d, int8_t p, void *fb) { (void)d; (void)p; (void)fb; return 0; }
static int f_blend(void *d, int8_t p, void *c) { (void)d; (void)p; (void)c; return 0; }

/* All of `n` are there and in the note */
static void has(void *const *fb, int n) {
    for (int i = 0; i < n; i++) {
        char line[64];
        assert(fb[i]);
        const mem_t *m = PTR(fb[i], FRM_MEM);
        snprintf(line, sizeof line, "\nat=0x%llx size=%u\n", (unsigned long long)m->at, m->size);
        assert(strstr(note(), line));
    }
}
static void ends(int n) {
    char line[32];
    snprintf(line, sizeof line, "\nend=%d\n", n);
    assert(strstr(note(), line));
}
static void closes(fpvos_video_out *v) {
    g_released_noted = -1;
    fpvos_video_close(v);
    assert(g_released_noted == 0 && !*note());
}
static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

int main(void) {
    char cmd[400];
    assert(mkdtemp(g_root) && setenv("TG_RUN_ROOT", g_root, 1) == 0);
    snprintf(cmd, sizeof cmd, "mkdir -p '%s/radio'", g_root);
    assert(system(cmd) == 0);
    snprintf(g_stat, sizeof g_stat, "%s/stat", g_root);
    snprintf(g_boot, sizeof g_boot, "%s/boot", g_root);
    snprintf(g_path, sizeof g_path, "%s/radio/places-%d", g_root, (int)getpid());
    put(g_stat, "7 (fpvos_view) S 1 7 7 0 -1 4194560 100 0 0 0 5 6 0 0 -11 0 14 0 4711 1000 200\n");
    put(g_boot, "this-start\n");
    H.loaded = 1;
    H.device_open = f_open; H.device_start = f_start; H.device_close = f_close; H.decstrm = f_decstrm;
    H.mem_alloc = f_alloc; H.mem_map = f_map; H.mem_at = f_at; H.mem_size = f_size;
    H.display_open = f_dopen; H.display_close = f_dclose; H.aquire_plane = f_acquire; H.release_plane = f_release;
    H.reg_pop_cb = f_pop; H.push_frame = f_push; H.blending_set = f_blend;

    fpvos_video_out *v = fpvos_video_open(FPVOS_CODEC_HEVC, 1920, 1080, 0, 0);
    assert(v && !v->big);
    has(v->frame, N_FRAME_BUFS);
    ends(N_FRAME_BUFS);
    assert(soft_open(v) == 0);                                  /* a panel of the home screen: some more, in between */
    has(v->frame, N_FRAME_BUFS);
    has(v->big_frame, N_SOFT_BUFS);
    ends(N_FRAME_BUFS + N_SOFT_BUFS);                           /* and not the small copies: they are never shown */
    v->soft = v->follow = 1;
    fpvos_video_panel(v, g_root, 1);                            /* and the rest of them */
    has(v->big_frame, N_BIG_BUFS);
    ends(N_FRAME_BUFS + N_BIG_BUFS);
    closes(v);

    v = fpvos_video_open(FPVOS_CODEC_HEVC, 1280, 720, 0, 0);    /* made larger; its own as they are should the engine fail */
    assert(v && v->big);
    has(v->frame, N_FRAME_BUFS);
    has(v->big_frame, N_BIG_BUFS);
    ends(N_FRAME_BUFS + N_BIG_BUFS);
    closes(v);

    v = fpvos_video_open(FPVOS_CODEC_HEVC, 1280, 720, 0, 2);    /* strips, and then none come: more than ever otherwise */
    assert(v && v->big);
    has(v->joined, N_JOINED);
    has(v->big_frame, N_BIG_BUFS);
    ends(N_JOINED + N_BIG_BUFS);
    assert(fpvos_video_submit_au(v, (const uint8_t *)"a", 1, 1) == 0);
    has(v->frame, N_FRAME_BUFS);
    has(v->joined, N_JOINED);
    ends(N_FRAME_BUFS + N_JOINED + N_BIG_BUFS);
    closes(v);

    H.mem_size = NULL;                                          /* another library: the picture is there, the note is not */
    v = fpvos_video_open(FPVOS_CODEC_HEVC, 1920, 1080, 0, 0);
    assert(v && !*note());
    closes(v);

    snprintf(cmd, sizeof cmd, "rm -rf '%s'", g_root);
    assert(system(cmd) == 0);
    printf("fpvos_places: ok\n");
    return 0;
}
