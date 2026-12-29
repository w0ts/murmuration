/* canvas.h against a made-up HAL. video_test <a file to write> */
#include <assert.h>
#include <unistd.h>

#include "../canvas.h"

enum { SIZE = 4096 };
static int allocs, maps, syncs, frees, fail_alloc, fail_map, fail_sync, fail_free;
static uint32_t flags;

static int f_alloc(void *i, void **m, uint32_t s, uint32_t a, uint32_t b, uint32_t f) {
    (void)i; (void)a; (void)b;
    allocs++;
    flags = f;
    *m = &allocs;               /* what a refusal leaves there means nothing */
    if (fail_alloc) return -1;
    *m = malloc(s);
    memset(*m, 0x5a, s);
    return 0;
}
static int f_map(void *m, void **v) { maps++; *v = fail_map ? NULL : m; return 0; }
static int f_sync(void *m, uint32_t d) { (void)m; assert(d == 1 && frees < maps); syncs++; return fail_sync; }
static int f_free(void *m) { frees++; free(m); return fail_free; }
static const ui_canvas_hal HAL = { f_alloc, f_map, f_sync, f_free };

static const char *heap(const char *path, long long n) {
    FILE *f = fopen(path, "w");
    assert(f);
    fprintf(f, "carveout\n largest_free_buf size: 104857600\n free size: %lld\n", n);
    fclose(f);
    return path;
}

static void blank(const ui_canvas *c) {
    assert(c->px);
    for (int i = 0; i < SIZE / 4; i++) assert(!c->px[i]);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    const char *file = heap(argv[1], UI_CANVAS_KEEP + SIZE);
    ui_canvas c = ui_canvas_take(&HAL, NULL, file, SIZE);
    blank(&c);
    assert(c.mem && flags == UI_CANVAS_CACHED);
    assert(ui_canvas_give(&HAL, &c) == 0 && syncs == 1 && frees == 1 && !c.px && !c.mem);

    c = ui_canvas_take(&HAL, NULL, heap(file, UI_CANVAS_KEEP + SIZE - 1), SIZE);        /* too little would stay */
    blank(&c);
    assert(!c.mem && allocs == 1 && ui_canvas_give(&HAL, &c) == 0 && frees == 1);

    unlink(file);                                                                       /* not known */
    c = ui_canvas_take(&HAL, NULL, file, SIZE);
    blank(&c);
    assert(!c.mem && allocs == 1 && ui_canvas_give(&HAL, &c) == 0);

    c = ui_canvas_take(NULL, NULL, "", SIZE);
    blank(&c);
    assert(!c.mem && ui_canvas_give(NULL, &c) == 0);

    heap(file, 1LL << 28);
    fail_alloc = 1;
    c = ui_canvas_take(&HAL, NULL, file, SIZE);
    fail_alloc = 0;
    blank(&c);
    assert(!c.mem && allocs == 2 && frees == 1 && ui_canvas_give(&HAL, &c) == 0);

    fail_map = 1;
    c = ui_canvas_take(&HAL, NULL, file, SIZE);
    fail_map = 0;
    blank(&c);
    assert(!c.mem && frees == 2 && ui_canvas_give(&HAL, &c) == 0);

    c = ui_canvas_take(&HAL, NULL, file, SIZE);
    void *still = c.mem;
    fail_sync = 1;
    assert(ui_canvas_give(&HAL, &c) == -1 && frees == 2 && !c.px);                      /* not freed: it stays ours */
    fail_sync = 0;
    free(still);

    c = ui_canvas_take(&HAL, NULL, file, SIZE);
    fail_free = 1;
    assert(ui_canvas_give(&HAL, &c) == -1 && frees == 3 && !c.px);
    unlink(file);
    puts("ok");
    return 0;
}
