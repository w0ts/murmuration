/* over.c's made-up display library: says on stderr what is called. A frame comes back when the next one is shown.
 * FAKE=refuse|push|hang. The first pixel, the one at 100,50 and the last of each frame are said too */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int is(const char *w) { const char *f = getenv("FAKE"); return f && !strcmp(f, w); }
static int some;
static uint32_t size;
static int (*back)(void *, int8_t, void *, void *);
static void *shown;
int duss_hal_attach_ion_mem, duss_hal_detach_ion_mem, duss_hal_attach_disp, duss_hal_detach_disp;
int duss_hal_initialize(void *d) { return !d; }
int duss_hal_device_open(const char *n, void *c, void **h) { (void)n; (void)c; *h = &some; return 0; }
int duss_hal_device_start(void *h, void *c) { (void)c; return !h; }
int duss_hal_mem_alloc(void *i, void **m, uint32_t s, uint32_t a, uint32_t b, uint32_t c) { (void)i; (void)a; (void)b; (void)c; size = s; return !(*m = calloc(2, s)); }
int duss_hal_mem_map(void *m, void **v) { *v = m; return 0; }
/* The display sees what was brought out: the second half of each memory. Only from the start on: nobody has seen DJI's do it from elsewhere */
int duss_hal_mem_sync_ext(void *m, uint32_t d, uint32_t from, size_t n) {
    if (is("no_ext")) return -1;
    if (d != 1 || !n || from || n % 64 || from + n > size) { fprintf(stderr, "brought out: %u and %zu more\n", from, n); exit(8); }
    memcpy((char *)m + size + from, (char *)m + from, n);
    if (n < size) fprintf(stderr, "a part\n");
    return 0;
}
int duss_hal_mem_sync(void *m, uint32_t d) { memcpy((char *)m + size, m, size); return d != 1; }
int duss_hal_display_open(void *d, void **o, uint8_t v) { (void)d; *o = &some; return v; }
int duss_hal_display_aquire_plane(void *d, uint8_t m, int8_t *p) { (void)d; if (is("refuse")) return -1; fprintf(stderr, "take %d %d\n", *p, m); return 0; }
int duss_hal_display_release_plane(void *d, int8_t p) { (void)d; fprintf(stderr, "give %d\n", p); return 0; }
int duss_hal_display_register_frame_cycle_callback(void *d, int8_t p, int (*cb)(void *, int8_t, void *, void *), void *u) { (void)d; (void)p; (void)u; back = cb; return 0; }
int duss_hal_display_push_frame(void *d, int8_t p, void *f) {
    if (is("hang")) for (;;) pause();
    if (is("push")) return -1;
    const uint32_t *px = *(uint32_t **)((uint8_t *)f + 0x20);
    fprintf(stderr, "push %d %08x %08x %08x\n", p, px[0], px[50 * 1920 + 100], px[1920 * 1080 - 1]);
    const char *to = getenv("DUMP");
    if (to) {
        char new[300];
        snprintf(new, sizeof new, "%s.new", to);
        FILE *out = fopen(new, "wb");
        if (!out || fwrite((const char *)px + size, 1, size, out) != size || fclose(out) || rename(new, to)) exit(6);
    }
    if (memcmp(px, (const char *)px + size, size)) { fprintf(stderr, "not all of it was brought out\n"); exit(7); }
    if (f == shown) { fprintf(stderr, "the shown frame was changed\n"); exit(9); }
    if (shown) back(d, p, shown, NULL);
    shown = f;
    return 0;
}
int duss_hal_display_plane_blending_set(void *d, int8_t p, void *b) { (void)d; (void)p; fprintf(stderr, "order %d\n", ((uint8_t *)b)[9]); return 0; }
