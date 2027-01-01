/*
 * aircraft.c — the FPVOS row in the stock Select Aircraft menu (Goggles 3, fw 01.00.1600; Goggles N3, fw 01.00.0900).
 *
 * After aircraft.c of OpenOFDM and aircraft_switch.c of the Analog mod, whose RE-aircraft-switch.md has the class map.
 * Select Aircraft is a radio group fed by DuStatusMenuUavSwitchItemMenuDataSource. Three pointers are replaced:
 *
 *   vtable Size   what was there + 1
 *   vtable At     the extra index returns a copy of a stock tile, "FPVOS", with a picture of its own (assets/tile.rgba)
 *   GOT setter    a press on it starts a session, or opens the channel list while a session runs. A press on
 *                 another row ends a running session: an aircraft of DJI's then goes on to what was there, another mod's
 *                 row does not, since it would take the radio before it is back (press it again then)
 *
 * During a session the row has the tick. DJI's menu drops a press on the ticked row, so the getter answers "none" while a
 * press is looked at: FPVOS can open the list, and the aircraft DJI's UI still has can end the session.
 *
 * Another program may have the list of all receivers, and end a session that it did not start: while the process whose number is in
 * run/fpvos/chooser lives, there is no row.
 *
 * What was there is called through, whatever it is. Put in after the rows of the Analog mod (at once) and OpenOFDM
 * (3 s), so theirs come before this one and their presses pass through here.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <unistd.h>

#include "tg.h"
#include "fpvos_by_home.h"
#include "fpvos_session.h"
#include "fpvos_sym.h"
#include "osd.h"
#include "tg_fpvos_contract.h"
#include "tg_request.h"

/* The UI build and the menu offset they are for: contract.json's stock_menu, per goggles. */
#define BUILD_LINE "ro.build.version.incremental=" TG_STOCK_MENU_BUILD
#define SET_GOT_FROM_VMT TG_STOCK_MENU_SET_GOT
#define SLOT_SIZE 11
#define SLOT_AT   12
#define SETTLE_MS 6000              /* after libew_gls.so: the other mods' rows come first */
#define UAV_INDEX 0x230             /* DuStatusMenuUavSwitchDataSource: the current aircraft's row */

/* MxBindableMenuItemData */
#define TILE_VALUE 32
#define TILE_TITLE 128
#define TILE_IDENT 136
#define TILE_TYPE  144
#define TILE_TYPE_UAV_SWITCH 0x17

typedef struct { void *obj; void *fn; } slot_t;

typedef struct {
    void **ds_vmt, **set_slot;
    int   (*size)(void *ds);
    int   (*stock_size)(void *ds);  /* DJI's own: the rows from there on are other mods' */
    void *(*at)(void *ds, int index);
    void  (*set)(void *self, int index);
    void  *dismiss;
    const void *value_class;
    void *(*new_str)(const char *);
    void *(*share_str)(void *);
    void *(*new_obj)(const void *cls, long arg);
    void *(*copy_tile)(void *tile);
    void  (*post)(slot_t slot, void *sender);
    /* optional, for the tile's own picture: without them it has none */
    void  (*set_bitmap)(void *value, void *bitmap);
    void *(*create_bmp)(int, uint64_t, uint64_t, int);
    void *(*lock_bmp)(void *, int, uint64_t, uint64_t, int, int);
    void  (*unlock_bmp)(void *);
    const void *res_bmp;
} ew_syms_t;

static const tg_host *H;
static ew_syms_t g_ew;
static int g_row = -1;              /* the index of the FPVOS row last handed to the menu */
static int g_stock_rows;
static char g_launch[192], g_lock[256], g_leave[256], g_chooser[256];

#define NOTE(lvl, ...) do { if (H) TG_LOG(H, lvl, __VA_ARGS__); } while (0)

static int launch(const char *line)
{
    char path[TG_REQUEST_PATH];
    return tg_request_put(g_launch, "fpvos", line, strlen(line), path, sizeof path);
}

/* The session looks for this file (service/fpvos_session.c) */
static void leave(void)
{
    const int fd = open(g_leave, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd >= 0) close(fd);
    else NOTE(TG_WARN, "another aircraft was chosen, but the session cannot be told");
}

/* ---- the tile's picture, as stock_ui.c of the Analog mod makes its own ---- */

#define TILE_W 200                  /* of DuStatusMenuUavSwitchIndexedImageMenuItem's image */
#define TILE_H 120
static unsigned char g_icon[TILE_W * TILE_H * 4];   /* premultiplied BGRA, as the UI has it */
static int g_icon_ok;
static uint64_t xy(int x, int y) { return (uint32_t)x | (uint64_t)(uint32_t)y << 32; }

/* NC01: "NC01", width, height (LE32), RGBA; into the middle */
static int icon_load(const char *path)
{
    static unsigned char line[TILE_W * 4];
    unsigned char h[12];
    g_icon_ok = 0;
    memset(g_icon, 0, sizeof g_icon);
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    if (read(fd, h, 12) == 12 && !memcmp(h, "NC01", 4)) {
        const int w = h[4] | h[5] << 8, n = h[8] | h[9] << 8, x0 = (TILE_W - w) / 2, y0 = (TILE_H - n) / 2;
        g_icon_ok = w > 0 && n > 0 && w <= TILE_W && n <= TILE_H;
        for (int y = 0; g_icon_ok && y < n; y++) {
            if (read(fd, line, (size_t)w * 4) != w * 4) { g_icon_ok = 0; break; }
            for (int x = 0; x < w; x++) {
                unsigned char *d = g_icon + ((y0 + y) * TILE_W + x0 + x) * 4;
                const unsigned a = line[4 * x + 3];
                for (int c = 0; c < 3; c++) d[c] = (unsigned char)((line[4 * x + 2 - c] * a + 127) / 255);
                d[3] = (unsigned char)a;
            }
        }
    }
    close(fd);
    return g_icon_ok;
}

/* A ResourcesBitmap around a new bitmap with the picture; NULL: none, and it is not tried again */
static void *tile_bitmap(void)
{
    if (!g_icon_ok || !g_ew.set_bitmap || !g_ew.create_bmp || !g_ew.lock_bmp || !g_ew.unlock_bmp || !g_ew.res_bmp) return NULL;
    g_icon_ok = 0;
    unsigned char *raw = g_ew.create_bmp(0, xy(TILE_W, TILE_H), 0, 1);
    unsigned char *lk = raw ? g_ew.lock_bmp(raw, 0, 0, xy(TILE_W, TILE_H), 0, 1) : NULL;
    unsigned char *o = NULL;
    if (lk) {
        unsigned char *px = *(unsigned char **)lk;
        const int dx = *(int *)(lk + 8), dy = *(int *)(lk + 12), ok = px && dx == 4 && dy >= TILE_W * 4;
        for (int y = 0; ok && y < TILE_H; y++) memcpy(px + (long)y * dy, g_icon + y * TILE_W * 4, TILE_W * 4);
        g_ew.unlock_bmp(lk);
        o = ok ? g_ew.new_obj(g_ew.res_bmp, 0) : NULL;
    }
    if (!o) {
        NOTE(TG_WARN, "FPVOS tile: the UI gives no bitmap, it stays without a picture");
        return NULL;
    }
    *(void **)(o + 40) = raw;
    memcpy(o + 48, raw + 12, 4);
    memcpy(o + 52, raw + 20, 4);
    memcpy(o + 56, raw + 4, 8);
    o[65] = 1;
    g_icon_ok = 1;
    return o;
}

/* Built anew for every list: EW collects strings and objects that no live object refers to */
static void *make_tile(void *ds, int n)
{
    char *stock = NULL;
    for (int i = 0; i < n && !stock; i++) {
        char *t = g_ew.at(ds, i);
        if (t && *(int32_t *)(t + TILE_TYPE) == TILE_TYPE_UAV_SWITCH) stock = t;
    }
    if (!stock) return NULL;
    void *title = g_ew.new_str("FPVOS");
    void *value = g_ew.new_obj(g_ew.value_class, 0);
    void *icon = value ? tile_bitmap() : NULL;
    if (icon) g_ew.set_bitmap(value, icon);
    char *tile = title && value ? g_ew.copy_tile(stock) : NULL;
    if (!tile) return NULL;
    title = g_ew.share_str(title);
    *(void **)(tile + TILE_TITLE) = title;
    *(void **)(tile + TILE_IDENT) = title;
    *(void **)(tile + TILE_VALUE) = value;
    return tile;
}

static int chosen_elsewhere(void)
{
    if (fpvos_by_home()) return 1; /* also while that home screen is missing: nothing starts then (fpvos_by_home.h) */
    char text[16] = "", *end;
    const int fd = open(g_chooser, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const ssize_t got = read(fd, text, sizeof text - 1);
    close(fd);
    const long pid = got > 0 ? strtol(text, &end, 10) : 0;
    return pid > 0 && pid <= INT32_MAX && (kill((pid_t)pid, 0) == 0 || errno == EPERM);
}

static int hook_size(void *ds)
{
    const int n = g_ew.size(ds);
    g_stock_rows = g_ew.stock_size(ds); /* without our row too: hook_set() */
    if (chosen_elsewhere()) {
        g_row = -1;
        return n;
    }
    g_row = n > 0 ? n : -1;         /* the menu asks which row is ticked before it takes ours */
    return n > 0 ? n + 1 : n;
}

static void *hook_at(void *ds, int index)
{
    const int n = g_ew.size(ds);
    if (n <= 0 || index != n) return g_ew.at(ds, index);
    void *tile = make_tile(ds, n);
    g_row = tile ? index : -1;
    if (!tile) NOTE(TG_INFO, "no FPVOS row: tile not built");
    return tile;                    /* the radio group skips NULL */
}

static void hook_set(void *self, int index)
{
    const int on = fpvos_session_held(g_lock);
    if (g_row >= 0 && index == g_row) {
        if (launch(on ? "fpvos\n" : "fpvos --last\n") != 0) {
            NOTE(TG_WARN, "FPVOS pressed, but the launch request cannot be written");
            return;
        }
        NOTE(TG_INFO, "FPVOS -> %s", on ? "the channel list" : "a session");
    } else {
        if (!on) { g_ew.set(self, index); return; }
        leave();
        NOTE(TG_INFO, "row %d chosen: the session ends", index);
        /* The aircraft the UI still has: the stock setter would see nothing to do and leave the menu open */
        if (index < g_stock_rows && index != *(int32_t *)((char *)self + UAV_INDEX)) { g_ew.set(self, index); return; }
    }
    /* Posted, not called: the pressed row is still on the stack */
    g_ew.post((slot_t){ self, g_ew.dismiss }, self);
}

static __thread int t_press;        /* a press on a row is being looked at, its getter not asked yet */

static int ticked(int stock)
{
    if (!stock_osd_in_session() || g_row < 0) return stock;
    if (t_press) { t_press = 0; return -1; }
    return g_row;
}

__attribute__((visibility("default"))) int DuStatusMenuUavSwitchDataSource_OnGetToSetUavType(void *self)
{
    static int (*real)(void *);
    if (!real) *(void **)&real = tg_sym_next("DuStatusMenuUavSwitchDataSource_OnGetToSetUavType", NULL);
    return ticked(real ? real(self) : -1);
}

/* OK on a row of any such list: compares the getter with the row, then calls the setter */
__attribute__((visibility("default"))) void MxBindableBaseRadioGroupMenuItem_onActivate(void *self, void *sender)
{
    static void (*real)(void *, void *);
    if (!real) *(void **)&real = tg_sym_next("MxBindableBaseRadioGroupMenuItem_onActivate", NULL);
    t_press = 1;
    if (real) real(self, sender);
    t_press = 0;
}

/* ---- install ---- */

/* Vtable and GOT are RELRO: read-only after load, and left read-only */
static int poke(void **slot, void *value)
{
    const uintptr_t ps = (uintptr_t)sysconf(_SC_PAGESIZE);
    void *page = (void *)((uintptr_t)slot & ~(ps - 1));
    if (mprotect(page, ps, PROT_READ | PROT_WRITE) != 0) return 0;
    __atomic_store_n(slot, value, __ATOMIC_RELEASE);
    mprotect(page, ps, PROT_READ);
    return 1;
}

static int aircraft_install(const ew_syms_t *s)
{
    if (!s->ds_vmt || !s->set_slot || !s->dismiss || !s->value_class || !s->new_str || !s->share_str ||
        !s->new_obj || !s->copy_tile || !s->post || !s->stock_size) {
        NOTE(TG_WARN, "aircraft row: not installed, a symbol is missing");
        return 0;
    }
    void **size = &s->ds_vmt[SLOT_SIZE], **at = &s->ds_vmt[SLOT_AT];
    g_ew = *s;
    g_ew.size = (int (*)(void *))*size;         /* what is there, whoever put it */
    g_ew.at = (void *(*)(void *, int))*at;
    g_ew.set = (void (*)(void *, int))*s->set_slot;
    if (!g_ew.size || !g_ew.at || !g_ew.set) {
        NOTE(TG_WARN, "aircraft row: not installed, a slot is empty");
        return 0;
    }
    /* Size last: the list must not grow before At and the setter know the extra row */
    if (!poke(s->set_slot, (void *)hook_set) || !poke(at, (void *)hook_at) || !poke(size, (void *)hook_size)) {
        NOTE(TG_ERROR, "aircraft row: not installed, mprotect failed");
        return 0;
    }
    NOTE(TG_INFO, "aircraft row: FPVOS added to Select Aircraft");
    return 1;
}

#ifndef FPVOS_AIRCRAFT_TEST /* the device side */

static int build_ok(const char *prop)
{
    const size_t len = strlen(BUILD_LINE);
    while (prop) {
        if (!strncmp(prop, BUILD_LINE, len) && (prop[len] == 0 || prop[len] == '\n' || prop[len] == '\r')) return 1;
        prop = strchr(prop, '\n');
        if (prop) prop++;
    }
    return 0;
}

static void resolve(void *h, ew_syms_t *s)
{
    memset(s, 0, sizeof *s);
#define SYM(field, name) (*(void **)(&s->field) = dlsym(h, name))
    SYM(ds_vmt, "__vmt_DuStatusMenuUavSwitchItemMenuDataSource");
    SYM(dismiss, "DuStatusMenuUavSwitchDataSource_DismissCurrentMenu");
    SYM(value_class, "__vmt_MxBindableMenuItemIndexedImageValue");
    SYM(new_str, "EwNewStringAnsi");
    SYM(share_str, "EwShareString");
    SYM(new_obj, "EwNewObjectIndirect");
    SYM(copy_tile, "MxBindableMenuItemData_CreateCopy");
    SYM(post, "EwPostSignal");
    SYM(stock_size, "DuStatusMenuUavSwitchItemMenuDataSource_Size");
    SYM(set_bitmap, "MxBindableMenuItemIndexedImageValue_OnSetBitmap");
    SYM(create_bmp, "EwCreateBitmap");
    SYM(lock_bmp, "EwLockBitmap");
    SYM(unlock_bmp, "EwUnlockBitmap");
    SYM(res_bmp, "__vmt_ResourcesBitmap");
#undef SYM
    if (s->ds_vmt) s->set_slot = (void **)((char *)s->ds_vmt + SET_GOT_FROM_VMT);
}

/* A slot may only be replaced if it holds what belongs there: the function of that name, or another mod's hook over it
 * (theirs were put in before; every mod exports tg_mod_init). Anything else means the offset is not for this build. */
static int slot_holds(void *value, const char *name)
{
    if (!value) return 0;
    if (value == tg_sym(name)) return 1;
    Dl_info info;
    if (!dladdr(value, &info) || !info.dli_fname) return 0;
    void *h = dlopen(info.dli_fname, RTLD_NOW | RTLD_NOLOAD);
    if (!h) return 0;
    const int mod = dlsym(h, "tg_mod_init") != NULL;
    dlclose(h);
    return mod;
}

static int slots_match(const ew_syms_t *s)
{
    if (!s->ds_vmt || !s->set_slot) return 0;
    /* set_slot is computed: only read it if it is inside the library the vtable is in */
    Dl_info vmt, slot;
    if (!dladdr(s->ds_vmt, &vmt) || !dladdr(s->set_slot, &slot) || vmt.dli_fbase != slot.dli_fbase) return 0;
    return slot_holds(s->ds_vmt[SLOT_SIZE], "DuStatusMenuUavSwitchItemMenuDataSource_Size") &&
           slot_holds(s->ds_vmt[SLOT_AT], "DuStatusMenuUavSwitchItemMenuDataSource_At") &&
           slot_holds(*s->set_slot, "DuStatusMenuUavSwitchDataSource_OnSetToSetUavType");
}

/* The loader runs before dji_glasses has loaded libew_gls.so */
static void *worker(void *arg)
{
    (void)arg;
    char files[200], tile[256];
    if (H->path(TG_PATH_KIND_FILES, NULL, files, sizeof files) > 0) {
        snprintf(tile, sizeof tile, "%s/assets/tile.rgba", files);
        if (!icon_load(tile)) NOTE(TG_WARN, "FPVOS tile: no picture");
    }
    for (int i = 0; i < 160; i++) {     /* up to 40 s */
        void *h = dlopen("libew_gls.so", RTLD_NOW | RTLD_NOLOAD);
        if (!h) h = dlopen("/system/lib64/libew_gls.so", RTLD_NOW | RTLD_NOLOAD);
        if (h) {
            usleep(SETTLE_MS * 1000);
            ew_syms_t s;
            resolve(h, &s);
            if (slots_match(&s)) aircraft_install(&s);
            else NOTE(TG_WARN, "aircraft row: not installed, the menu does not match its symbols");
            return NULL;
        }
        usleep(250 * 1000);
    }
    NOTE(TG_WARN, "aircraft row: not installed, libew_gls.so never loaded");
    return NULL;
}

void aircraft_start(const tg_host *host)
{
    H = host;
    snprintf(g_launch, sizeof g_launch, "%s/%s", TG_PATH_RUN, TG_FILE_LAUNCH);
    char run[200];
    if (H->path(TG_PATH_KIND_RUN, NULL, run, sizeof run) <= 0) return;
    snprintf(g_lock, sizeof g_lock, "%s/" TG_FPVOS_LOCK_FILE, run);
    snprintf(g_chooser, sizeof g_chooser, "%s/" TG_FPVOS_CHOOSER_FILE, run);
    snprintf(g_leave, sizeof g_leave, "%s/" TG_FPVOS_LEAVE_FILE, run);
    char buf[16384];
    const int fd = open("/system/build.prop", O_RDONLY | O_CLOEXEC);
    const ssize_t n = fd >= 0 ? read(fd, buf, sizeof buf - 1) : -1;
    if (fd >= 0) close(fd);
    buf[n > 0 ? n : 0] = 0;
    if (!build_ok(buf)) {       /* the offsets are for this one build */
        TG_LOG(H, TG_WARN, "aircraft row: off, needs the firmware of build " TG_STOCK_MENU_BUILD);
        return;
    }
    pthread_t th;
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    if (pthread_create(&th, &a, worker, NULL) != 0) TG_LOG(H, TG_ERROR, "aircraft row: off, no worker thread");
    pthread_attr_destroy(&a);
}
#endif
