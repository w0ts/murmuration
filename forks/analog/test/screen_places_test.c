/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* The note of where the pictures are (picture_places.h), as view/screen.c writes it: there before the first picture can be, the same
 * through DJI's camera view, and gone before the plane is. The display is a pretended one. Run by screen.test.ts */
static char g_stat[300], g_boot[300];
#define PLACES_STAT g_stat
#define PLACES_BOOT_ID g_boot
#include <stdatomic.h>
#include "../view/screen.c"

void quickkey_start(void) {}
void quickkey_stop(void) {}

static int fails, checks;
#define CHECK(c) do { checks++; if (!(c)) { printf("FAIL %d: %s\n", __LINE__, #c); fails++; } } while (0)

typedef struct { uint64_t at; uint32_t size; uint8_t *bytes; } mem_t;
static mem_t g_mem[BUFS];
static int g_mems, g_unknown, g_released_noted = -1, g_dev, g_plane_noted = -1;
static char g_root[] = "/tmp/analog_places_XXXXXX", g_path[300];
static const char *note(void) {
    static char text[2048];
    return places_read(g_path, text, sizeof text) == 0 ? text : "";
}
static int has(const mem_t *m) {
    char line[64];
    snprintf(line, sizeof line, "\nat=0x%llx size=%u\n", (unsigned long long)m->at, m->size);
    return strstr(note(), line) != NULL;
}
static int f_alloc(void *ion, void **mem, uint32_t size, uint32_t a, uint32_t b, uint32_t c) {
    (void)ion; (void)a; (void)b; (void)c;
    if (g_mems >= BUFS) return -1;
    mem_t *m = &g_mem[g_mems];
    *m = (mem_t){ 0x20000000u + (uint64_t)g_mems++ * 0x400000u, size, calloc(1, size) };
    *mem = m;
    return 0;
}
static int f_map(void *mem, void **va) { *va = ((mem_t *)mem)->bytes; return 0; }
static int f_at(void *mem, uint64_t *at) { *at = ((mem_t *)mem)->at; return 0; }
static int f_size(void *mem, uint32_t *size) { *size = ((mem_t *)mem)->size; return 0; }
static int f_msync(void *mem, uint32_t f) { (void)mem; (void)f; return 0; }
static int f_open(const char *name, void *c, void **out) { (void)name; (void)c; *out = &g_dev; return 0; }
static int f_start(void *d, void *c) { (void)d; (void)c; return 0; }
static int f_close(void *d) { (void)d; return 0; }
static int f_acquire(void *d, uint8_t m, int8_t *p) { (void)d; (void)m; *p = VIDEO0; g_plane_noted = *note() != 0; return 0; }
static int f_release(void *d, int8_t p) { (void)d; (void)p; g_released_noted = *note() != 0; return 0; }
static int f_dopen(void *d, void **out, uint8_t v) { (void)v; *out = d; return 0; }
static int f_dclose(void *d, void **p) { (void)d; *p = NULL; return 0; }
static int f_ok(void *d, int8_t p, void *c) { (void)d; (void)p; (void)c; return 0; }
static int f_cycle(void *d, int8_t p, pop_cb_t cb, void *u) { (void)d; (void)p; (void)cb; (void)u; return 0; }
static int f_push(void *d, int8_t p, void *fb) { (void)d; (void)p; g_unknown += !has(PTR(fb, FRM_MEM)); return 0; }
static int f_sync(void *d) { (void)d; return 0; }
static int f_out(void *d, uint8_t on) { (void)d; (void)on; return 0; }
static int f_get(void *d, void *w) { (void)d; memcpy(w, NTSC, sizeof NTSC); return 0; }
static int f_mode(void *d, void *w) { (void)d; *(uint32_t *)w = 0; return 0; }
static int f_set(void *d, void *w) { (void)d; (void)w; return 0; }

static atomic_int g_quit;
static void *display(void *arg) {                               /* core.display: who has the lease may have the panel */
    (void)arg;
    char hide[300], ack[300];
    snprintf(hide, sizeof hide, "%s/%s", g_root, TG_FILE_GUI_HIDE);
    snprintf(ack, sizeof ack, "%s/%s", g_root, TG_FILE_GUI_HIDDEN);
    while (!atomic_load(&g_quit)) {
        const int fd = open(hide, O_RDONLY | O_CLOEXEC), held = fd >= 0 && flock(fd, LOCK_SH | LOCK_NB) != 0;
        if (fd >= 0) close(fd);
        const int a = held ? open(ack, O_WRONLY | O_CREAT | O_CLOEXEC, 0644) : -1;
        if (a >= 0) close(a);
        usleep(2000);
    }
    return NULL;
}
static int now(void) { return 1; }
static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    if (!f || fputs(text, f) < 0 || fclose(f)) exit(2);
}

int main(void) {
    char cmd[400], before[2048];
    if (!freopen("/dev/null", "w", stderr) || !mkdtemp(g_root) || setenv("TG_RUN_ROOT", g_root, 1)) return 2;
    snprintf(cmd, sizeof cmd, "mkdir -p %s/radio %s/display", g_root, g_root);
    if (system(cmd)) return 2;
    snprintf(g_stat, sizeof g_stat, "%s/stat", g_root);
    snprintf(g_boot, sizeof g_boot, "%s/boot", g_root);
    snprintf(g_path, sizeof g_path, "%s/radio/places-%d", g_root, (int)getpid());
    put(g_stat, "7 (analog_view) S 1 7 7 0 -1 4194560 100 0 0 0 5 6 0 0 -11 0 14 0 4711 1000 200\n");
    put(g_boot, "this-start\n");
    H.device_open = f_open; H.device_start = f_start; H.device_close = f_close; H.display_open = f_dopen; H.display_close = f_dclose;
    H.mem_alloc = f_alloc; H.mem_map = f_map; H.mem_sync = f_msync; H.mem_at = f_at; H.mem_size = f_size;
    H.aquire_plane = f_acquire; H.release_plane = f_release; H.blending_set = f_ok; H.on_frame_cycle = f_cycle; H.push_frame = f_push;
    H.wait_sync = f_sync; H.output = f_out; H.timing_get = f_get; H.timing_set = f_set; H.mode_get = f_mode; H.mode_set = f_set;
    pthread_t t;
    if (pthread_create(&t, NULL, display, NULL)) return 2;

    S.width = 1440; S.height = 1080;
    CHECK(make_buffers(1440, 1080) == 0 && !*note());           /* ready before its turn: nothing is said yet */
    S.ready = 1;
    CHECK(screen_open(1440, 1080, now) == 0 && g_plane_noted == 1);
    for (int i = 0; i < BUFS; i++) CHECK(has(&g_mem[i]));
    CHECK(strstr(note(), "\nend=5\n"));
    snprintf(before, sizeof before, "%s", note());
    for (int i = 0; i < BUFS; i++) { screen_buf_t *b = screen_get(); CHECK(b && screen_push(b) == 0); }
    CHECK(screen_give() == 0 && !strcmp(before, note()));       /* the memory stays ours */
    CHECK(screen_take() == 0 && !strcmp(before, note()));
    screen_buf_t *b = screen_get();
    CHECK(b && screen_push(b) == 0 && !g_unknown);
    g_released_noted = -1;
    screen_close();
    CHECK(!*note() && g_released_noted == 0);

    H.mem_at = NULL;                                            /* another library: the picture is there, the note is not */
    CHECK(screen_open(1440, 1080, now) == 0 && !*note());
    screen_close();

    atomic_store(&g_quit, 1);
    pthread_join(t, NULL);
    snprintf(cmd, sizeof cmd, "rm -rf %s", g_root);
    if (system(cmd)) return 2;
    printf("%s (%d checks)\n", fails ? "FAILED" : "screen_places: ok", checks);
    return fails != 0;
}
