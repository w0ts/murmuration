/*
 * fpvos_aircraft_test.c — the FPVOS row over a pretended menu library: three aircraft of DJI's, optionally with a row of
 * another mod below ours. The vtable and the GOT slot have pages of their own. After OpenOFDM's aircraft_test.c.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define FPVOS_AIRCRAFT_TEST 1
static char g_by_home[80] = "/nowhere";
#define FPVOS_BY_HOME g_by_home
#include "../preload/aircraft.c"
#undef NDEBUG
#include <assert.h>
#include <sys/wait.h>
#include <dirent.h>
#include <stdlib.h>

#define STOCK 3
static int g_in_session;
int stock_osd_in_session(void) { return g_in_session; }
static char g_tiles[STOCK + 1][256], g_dir[] = "/tmp/fpvos_row_XXXXXX";
static int g_other, g_set, g_posted;
static void *const DISMISS = (void *)0x1234;

static int s_stock(void *ds) { (void)ds; return STOCK; }
static int s_size(void *ds) { (void)ds; return STOCK + g_other; }
static void *s_at(void *ds, int i) { (void)ds; return i >= 0 && i < STOCK + g_other ? g_tiles[i] : NULL; }
static void s_set(void *self, int i) { (void)self; g_set = i; }
static void *f_str(const char *s) { return strdup(s); }
static void *f_share(void *s) { return s; }
static void *f_obj(const void *c, long a) { (void)c; (void)a; return calloc(1, 80); }
static void *f_copy(void *t) { void *n = malloc(256); memcpy(n, t, 256); return n; }
static void f_post(slot_t s, void *sender) { (void)sender; g_posted += s.fn == DISMISS; }

/* The UI's bitmaps: rows with some room between them */
#define ROW (TILE_W * 4 + 32)
static unsigned char g_raw[64], g_lk[16], g_px[ROW * TILE_H], *g_px_at = g_px;
static int g_made, g_unlocked, g_no_lock;
static void *g_pic;
static void *f_create(int f, uint64_t size, uint64_t z, int n) {
    assert(!f && size == ((uint64_t)TILE_H << 32 | TILE_W) && !z && n == 1);
    g_made++;
    memset(g_px, 0x55, sizeof g_px);
    for (int i = 0; i < 64; i++) g_raw[i] = (unsigned char)i;
    return g_raw;
}
static void *f_lock(void *b, int n, uint64_t at, uint64_t size, int r, int w) {
    assert(b == g_raw && !n && !at && size == ((uint64_t)TILE_H << 32 | TILE_W) && !r && w == 1);
    const int d[2] = { 4, ROW };
    memcpy(g_lk, &g_px_at, 8);
    memcpy(g_lk + 8, d, 8);
    return g_no_lock ? NULL : g_lk;
}
static void f_unlock(void *l) { assert(l == g_lk); g_unlocked++; }
static void f_bitmap(void *value, void *bitmap) { assert(value); g_pic = bitmap; }

/* One that fills the tile, half of it fpvOS's green and half white. The one of the authors is not in every copy */
static void tile_make(const char *path) {
    const unsigned char h[12] = { 'N', 'C', '0', '1', TILE_W & 255, TILE_W >> 8, 0, 0, TILE_H & 255, TILE_H >> 8, 0, 0 };
    static unsigned char px[TILE_W * TILE_H][4];
    for (int i = 0; i < TILE_W * TILE_H; i++) memcpy(px[i], i % 2 ? (const unsigned char[4]){ 185, 240, 20, 255 } : (const unsigned char[4]){ 255, 255, 255, 255 }, 4);
    const int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    assert(fd >= 0 && write(fd, h, sizeof h) == (ssize_t)sizeof h && write(fd, px, sizeof px) == (ssize_t)sizeof px && close(fd) == 0);
}

static void picture(void *(*at)(void *, int), int row) {
    /* no file, one that is cut short, one too large: the row is there without a picture */
    char p[400];
    snprintf(p, sizeof p, "%s/tile", g_dir);
    unsigned char f[12 + 2 * 1 * 4] = { 'N', 'C', '0', '1', 2, 0, 0, 0, 2, 0, 0, 0, 200, 100, 50, 255, 200, 100, 50, 51 };
    assert(!icon_load(p) && at(NULL, row) && !g_made);
    for (int k = 0; k < 3; k++) {
        f[8] = k == 0 ? 2 : 1;           /* two rows said, one there; then right; then too wide */
        f[4] = k == 2 ? 201 : 2;
        const int fd = open(p, O_WRONLY | O_CREAT | O_TRUNC, 0644);
        assert(fd >= 0 && write(fd, f, sizeof f) == (ssize_t)sizeof f && close(fd) == 0);
        assert(icon_load(p) == (k == 1));
        if (k != 1) { assert(at(NULL, row) && !g_pic); continue; }
        assert(at(NULL, row) && g_made == 1 && g_unlocked == 1 && g_pic);
        const unsigned char *d = g_px + 59 * ROW + 99 * 4, is[8] = { 50, 100, 200, 255, 10, 20, 40, 51 };
        assert(!memcmp(d, is, 8) && !d[-1] && !d[8] && g_px[TILE_W * 4] == 0x55); /* in the middle, premultiplied */
        const unsigned char *o = g_pic;
        assert(*(void *const *)(o + 40) == g_raw && o[48] == 12 && o[52] == 20 && !memcmp(o + 56, g_raw + 4, 8) && o[65] == 1);
        g_pic = NULL;
    }

    /* one that fills the tile; every list gets a new one */
    tile_make(p);
    assert(icon_load(p));
    g_made = 0;
    assert(at(NULL, row) && g_pic && at(NULL, row) && g_made == 2);
    int lime = 0, white = 0;
    for (int i = 0; i < TILE_W * TILE_H; i++) {
        const unsigned char *d = g_px + i / TILE_W * ROW + i % TILE_W * 4;
        lime += d[0] < 40 && d[1] > 220 && d[2] > 150 && d[2] < 220;
        white += d[0] > 240 && d[1] > 240 && d[2] > 240;
    }
    assert(lime == TILE_W * TILE_H / 2 && white == TILE_W * TILE_H / 2);

    /* the UI gives no bitmap: the row stays, and it is not asked again */
    g_pic = NULL;
    g_no_lock = 1;
    assert(at(NULL, row) && at(NULL, row) && !g_pic && g_made == 3);
    g_no_lock = 0;
    assert(icon_load(p));
    g_px_at = NULL;
    assert(at(NULL, row) && at(NULL, row) && !g_pic && g_made == 4);
    g_px_at = g_px;
    /* a UI without these functions */
    assert(icon_load(p));
    unlink(p);
    g_ew.create_bmp = NULL;
    assert(at(NULL, row) && !g_pic && g_made == 4);
}

static const char *request(void) { /* the launch request, taken away; "" none */
    static char b[64];
    DIR *d = opendir(g_dir);
    b[0] = 0;
    for (struct dirent *e; (e = readdir(d));) {
        char p[400];
        if (strncmp(e->d_name, "launch-", 7)) continue;
        snprintf(p, sizeof p, "%s/%s", g_dir, e->d_name);
        const int fd = open(p, O_RDONLY);
        const ssize_t n = read(fd, b, sizeof b - 1);
        b[n > 0 ? n : 0] = 0;
        close(fd);
        unlink(p);
    }
    closedir(d);
    return b;
}

int main(void) {
    const size_t ps = (size_t)sysconf(_SC_PAGESIZE);
    void **vmt = mmap(NULL, ps, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    void **got = mmap(NULL, ps, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    assert(mkdtemp(g_dir));
    snprintf(g_launch, sizeof g_launch, "%s/launch-", g_dir);
    snprintf(g_lock, sizeof g_lock, "%s/lock", g_dir);
    snprintf(g_leave, sizeof g_leave, "%s/leave", g_dir);
    snprintf(g_chooser, sizeof g_chooser, "%s/chooser", g_dir);
    char self[1024] = { 0 };
    *(int32_t *)(self + UAV_INDEX) = 1; /* the UI's aircraft */
    for (int i = 0; i <= STOCK; i++) *(int32_t *)(g_tiles[i] + TILE_TYPE) = TILE_TYPE_UAV_SWITCH;

    ew_syms_t s = { .ds_vmt = vmt, .set_slot = got, .dismiss = DISMISS, .value_class = (void *)1, .new_str = f_str,
                    .share_str = f_share, .new_obj = f_obj, .copy_tile = f_copy, .post = f_post };
    vmt[SLOT_SIZE] = (void *)s_size; vmt[SLOT_AT] = (void *)s_at; got[0] = (void *)s_set;
    assert(!aircraft_install(&s) && vmt[SLOT_SIZE] == (void *)s_size); /* a symbol is missing: nothing changed */
    s.stock_size = s_stock;
    assert(aircraft_install(&s));
    int (*size)(void *) = (int (*)(void *))vmt[SLOT_SIZE];
    void *(*at)(void *, int) = (void *(*)(void *, int))vmt[SLOT_AT];
    void (*set)(void *, int) = (void (*)(void *, int))got[0];

    for (g_other = 0; g_other < 2; g_other++) { /* alone, then after another mod's row */
        const int row = STOCK + g_other;
        g_row = -1;
        g_in_session = 0;
        assert(size(NULL) == row + 1 && at(NULL, 0) == g_tiles[0]);
        assert(ticked(1) == 1);
        g_in_session = 1;
        assert(ticked(1) == row); /* before our tile was asked for */
        t_press = 1;
        assert(ticked(1) == -1 && ticked(1) == row); /* one question per press */
        g_in_session = 0;
        char *tile = at(NULL, row);
        assert(tile && !strcmp(*(char **)(tile + TILE_TITLE), "FPVOS"));

        /* no session: our row starts one, every other press goes on */
        g_posted = 0; g_set = -1;
        set(self, row);
        assert(!strcmp(request(), "fpvos --last\n") && g_posted == 1 && g_set == -1);
        for (int i = 0; i < row; i++) { set(self, i); assert(g_set == i); }
        assert(access(g_leave, F_OK) != 0 && !*request());

        const int fd = open(g_lock, O_RDWR | O_CREAT, 0644);
        assert(fd >= 0 && flock(fd, LOCK_EX | LOCK_NB) == 0);
        g_posted = 0; g_set = -1;
        set(self, row); /* the list */
        assert(!strcmp(request(), "fpvos\n") && g_posted == 1 && access(g_leave, F_OK) != 0);
        set(self, 1); /* the UI's own aircraft: ends the session, and closes the menu */
        assert(unlink(g_leave) == 0 && g_posted == 2 && g_set == -1);
        set(self, 2); /* another one: DJI's setter closes it */
        assert(unlink(g_leave) == 0 && g_posted == 2 && g_set == 2);
        if (g_other) { /* another mod's row must not take the radio yet */
            g_set = -1;
            set(self, STOCK);
            assert(unlink(g_leave) == 0 && g_posted == 3 && g_set == -1);
        }
        close(fd);
    }
    g_other = 0;
    /* another program has the list of receivers: no row while it lives */
    const pid_t gone = fork();
    if (!gone) _exit(0);
    assert(gone > 0 && waitpid(gone, NULL, 0) == gone);
    const struct { long pid; int row; } k_chooser[] = { { getpid(), 0 }, { gone, 1 }, { 0, 1 }, { -1, 1 }, { getpid(), 0 } };
    for (size_t i = 0; i < sizeof k_chooser / sizeof k_chooser[0]; i++) {
        FILE *f = fopen(g_chooser, "w");
        assert(f && fprintf(f, "%ld\n", k_chooser[i].pid) > 0 && fclose(f) == 0);
        assert(size(NULL) == STOCK + k_chooser[i].row && ticked(1) == 1);
        g_set = -1;
        set(self, 2);
        assert(g_set == 2 && !*request());
    }
    /* another program has the row: a DJI aircraft that is picked while a session runs is still taken, also with the first list of all */
    {
        FILE *f = fopen(g_chooser, "w");
        assert(f && fprintf(f, "%d\n", (int)getpid()) > 0 && fclose(f) == 0);
        const int lk = open(g_lock, O_RDWR | O_CREAT, 0644);
        assert(lk >= 0 && flock(lk, LOCK_EX) == 0);
        g_stock_rows = 0;
        g_set = -1;
        assert(size(NULL) == STOCK);
        set(self, 2);
        assert(g_set == 2);
        assert(close(lk) == 0);
        (void)request();
    }
    assert(unlink(g_chooser) == 0 && size(NULL) == STOCK + 1);
    /* a home screen runs the product, and nobody has the list: no row all the same, and so no press that starts a session */
    snprintf(g_by_home, sizeof g_by_home, "%s/by_home", g_dir);
    FILE *mark = fopen(g_by_home, "w");
    assert(mark && fclose(mark) == 0 && size(NULL) == STOCK && ticked(1) == 1);
    g_set = -1;
    set(self, STOCK);
    assert(!*request() && unlink(g_by_home) == 0 && size(NULL) == STOCK + 1);
    g_ew.set_bitmap = f_bitmap; g_ew.create_bmp = f_create; g_ew.lock_bmp = f_lock; g_ew.unlock_bmp = f_unlock; g_ew.res_bmp = (void *)2;
    picture(at, STOCK);
    char cmd[80];
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", g_dir);
    assert(system(cmd) == 0);
    printf("fpvos_aircraft_test: OK\n");
    return 0;
}
