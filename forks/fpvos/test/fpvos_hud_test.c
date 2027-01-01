/*
 * fpvos_hud_test.c — the reception HUD (service/fpvos_hud.c): what it makes of the receiver's numbers, its place on the screen, the overlay's
 * frame file, the goggles' battery, and its thread. `fpvos_hud_test FILE` also writes the usual picture of it as a PPM file, over grey.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include "../service/fpvos_hud.c"
#undef NDEBUG
#include <assert.h>
#include <stdlib.h>
#include <sys/stat.h>

#include "fpvos_tx_tpc.h"

#define L(dbm) ((uint32_t)((dbm) + 128))
#define LEVELS(r0, r1, a2, a3) (L(r0) | L(r1) << 8 | L(a2) << 16 | L(a3) << 24)
#define A2 (1u << G3H_A2)
#define A3 (1u << G3H_A3)
#define R0 (1u << G3H_R0)
#define R1 (1u << G3H_R1)

static g3h_cache_t cache;
static const fpvos_hud_set USUAL = { FPVOS_HUD_CENTER, FPVOS_HUD_TOP, FPVOS_HUD_MEDIUM };
static const fpvos_hud_in GOOD = { .ants = 15u, .levels = LEVELS(-58, -70, -50, -90), .video = 1, .quality = 100, .mhz = 5839 };

/* The modem's numbers: a step of its gain is 2 dB, 158000 the power that is aimed at */
static void test_levels(void) {
    assert(fpvos_ant_level(0u, 0u) == 0u && fpvos_ant_level(20u, 0u) == 0u);
    assert(fpvos_ant_level(0u, 158000u) == L(-85));
    assert(fpvos_ant_level(20u, 158000u) == L(-45));
    assert(fpvos_ant_level(0u, 15800u) == L(-95));
    assert(fpvos_ant_level(0u, 1u) >= 1u && fpvos_ant_level(43u, 0x7fffffffu) <= 255u);
}

static void test_params(void) {
    hud_shown shown = { 0 };
    g3h_params_t p;
    fpvos_hud_in in = GOOD;
    hud_params(&in, &USUAL, &shown, &p);
    assert(p.used == (A2 | A3 | R0 | R1) && p.shown == p.used && p.cvbs_ok && p.quality == 3 && !p.headband);
    assert(p.bars[G3H_R0] == 3 && p.bars[G3H_R1] == 2 && p.bars[G3H_A2] == 4 && p.bars[G3H_A3] == 0);
    assert(p.sig_db == -50 && !strcmp(p.channel, "5839"));
    /* one that clips is left out: dim, without bars, and not the level */
    in.ants = 15u & ~4u;
    hud_params(&in, &USUAL, &shown, &p);
    assert(p.used == (A3 | R0 | R1) && p.shown == (A2 | A3 | R0 | R1) && p.bars[G3H_A2] == 0 && p.sig_db == -58);
    /* a wobble is no redraw; no levels for a moment neither */
    in = GOOD;
    hud_params(&in, &USUAL, &shown, &p);
    in.levels = LEVELS(-58, -70, -51, -90);
    hud_params(&in, &USUAL, &shown, &p);
    assert(p.sig_db == -50);
    in.levels = 0u;
    hud_params(&in, &USUAL, &shown, &p);
    assert(p.sig_db == -50 && p.cvbs_ok && p.quality == 3);
    /* what gets lost: about 1, 5 and 20 % */
    in = GOOD;
    in.quality = 80; hud_params(&in, &USUAL, &shown, &p); assert(p.quality == 3);
    in.quality = 55; hud_params(&in, &USUAL, &shown, &p); assert(p.quality == 2);
    in.quality = 20; hud_params(&in, &USUAL, &shown, &p); assert(p.quality == 1 && p.cvbs_ok);
    in.quality = 100; hud_params(&in, &USUAL, &shown, &p); assert(p.quality == 3);
    /* weak for 2 s: amber, and as long until it is not */
    in.levels = LEVELS(-92, -95, -90, -97);
    for (int i = 1; i <= LOW; i++) { hud_params(&in, &USUAL, &shown, &p); assert(p.quality == (i < LOW ? 3 : 2)); }
    in.levels = GOOD.levels;
    for (int i = 1; i <= LOW; i++) { hud_params(&in, &USUAL, &shown, &p); assert(p.quality == (i < LOW ? 2 : 3)); }
    for (int i = 0; i < 100; i++) { in.levels = i & 1 ? GOOD.levels : LEVELS(-92, -95, -90, -97); hud_params(&in, &USUAL, &shown, &p); assert(p.quality == 3); }
    /* no pictures; no channel */
    in.video = in.mhz = 0;
    hud_params(&in, &USUAL, &shown, &p);
    assert(!p.cvbs_ok && !p.sig_db && !p.bars[G3H_A2] && !strcmp(p.channel, "--"));

    /* Goggles 3 6-antenna diversity mode: mixed rx_b2=0x01 (ANT2 nose#1 + ANT1 paddle#2 + headband H0/H1), 2T(2+1) */
    hud_shown shown6 = { 0 };
    fpvos_hud_in in6 = GOOD;
    in6.levels = LEVELS(-52, -62, -45, -48); /* L0=H0(-52), L1=H1(-62), L2=A2(-45), L3=A1(-48) */
    in6.ant_div = 1u | (3u << 2) | (1u << 4) | (3u << 6); /* rx_b2=1, tx_cm=3, tx_b2=1, mode=auto */
    in6.ant_rssi = LEVELS(-58, -48, -45, -72); /* ANT0=-58, ANT1=-48, ANT2=-45, ANT3=-72 */
    hud_params(&in6, &USUAL, &shown6, &p);
    assert(p.shown == ((1u << G3H_ANTS) - 1u));
    assert(p.used == ((1u << G3H_H0) | (1u << G3H_H1) | (1u << G3H_R0) | (1u << G3H_A3)));
    assert(p.tx_mask == ((1u << G3H_R0) | (1u << G3H_A3)));
    assert(p.bars[G3H_A2] == 3 && p.bars[G3H_A3] == 4 && p.bars[G3H_R0] == 4 && p.bars[G3H_R1] == 2 && p.bars[G3H_H0] == 4 && p.bars[G3H_H1] == 3);
    assert(p.sig_db == -45 && !strcmp(g3h_ant_name(&p, G3H_A2), "A0") && !strcmp(g3h_ant_name(&p, G3H_H0), "H0"));
}

/* Each place and size: on the screen, within the buffers, and the parts of the strip clear of each other */
static void test_places(void) {
    for (int six = 0; six < 2; six++) for (int size = 0; size < G3H_SIZE_COUNT; size++) for (int side = FPVOS_HUD_LEFT; side <= FPVOS_HUD_CENTER; side++)
        for (int vpos = 0; vpos < 3; vpos++) for (int video = 0; video < 2; video++) {
            const fpvos_hud_set set = { side, vpos, size };
            hud_shown shown = { 0 };
            g3h_params_t p;
            fpvos_hud_in in = GOOD;
            if (six) {
                in.ant_div = 1u | (3u << 2) | (1u << 4) | (3u << 6);
                in.ant_rssi = LEVELS(-58, -48, -45, -72);
            }
            in.video = video;
            hud_params(&in, &set, &shown, &p);
            p.batt_pct = 100;
            g3h_update_cache(&cache, &p);
            assert(cache.main_valid && cache.main_w * cache.main_h <= G3H_MAIN_CAP);
            assert(cache.main_x >= 0 && cache.main_y >= 0 && cache.main_x + cache.main_w <= 1920 && cache.main_y + cache.main_h <= 1080);
            if (side == FPVOS_HUD_CENTER) assert(vpos == FPVOS_HUD_BOTTOM ? cache.main_y + cache.main_h == 1062 : cache.main_y == 18);
            else assert(side == FPVOS_HUD_LEFT ? cache.main_x == 52 : cache.main_x + cache.main_w == 1868);
        }
}

static ino_t inode(const char *p) { struct stat st; return stat(p, &st) == 0 ? st.st_ino : 0; }

static void test_file(const char *dir) {
    hud_out out = { .map = NULL };
    hud_shown shown = { 0 };
    fpvos_hud_set set = USUAL;
    fpvos_hud_in in = GOOD;
    g3h_params_t p;
    snprintf(out.path, sizeof out.path, "%s/overlay", dir);
    hud_params(&in, &set, &shown, &p);
    g3h_update_cache(&cache, &p);
    assert(hud_publish(&out, &cache) == 1 && out.map->magic == TG_POPUP_MAGIC && out.map->seq == 2u);
    const ino_t first = inode(out.path);
    assert(first && hud_publish(&out, &cache) == 0 && out.map->seq == 2u);
    in.mhz = 5740; /* the same file, and only the channel's part of it */
    hud_params(&in, &set, &shown, &p);
    g3h_update_cache(&cache, &p);
    assert(hud_publish(&out, &cache) == 1 && inode(out.path) == first && out.map->dx1 - out.map->dx0 < out.map->w / 4);
    set.size = FPVOS_HUD_LARGE; /* a new one */
    hud_params(&in, &set, &shown, &p);
    g3h_update_cache(&cache, &p);
    assert(hud_publish(&out, &cache) == 1 && inode(out.path) != first);
    set.side = FPVOS_HUD_OFF;
    hud_params(&in, &set, &shown, &p);
    g3h_update_cache(&cache, &p);
    assert(hud_publish(&out, &cache) == 1 && !out.map && !inode(out.path) && hud_publish(&out, &cache) == 0);
}

static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

static void test_battery(const char *dir) {
    char log[300];
    hud_battery b = BATTERY_NONE;
    snprintf(log, sizeof log, "%s/log", dir);
    battery_look(&b, log);
    assert(b.pct == -1);
    put(log, "x real_soc:84,bat_on_charge:0,a\nx real_soc:92,bat_on_charge:1,a\nx real_soc:9"); /* the last is still being written */
    battery_look(&b, log);
    assert(b.pct == 92 && b.charging == 1);
    for (int i = 1; i <= BATTERY_MISSED; i++) { battery_look(&b, log); assert(b.pct == (i < BATTERY_MISSED ? 92 : -1)); }
    put(log, "a new log\nx real_soc:50,bat_on_charge:0,a\n");
    battery_look(&b, log);
    assert(b.pct == 50 && !b.charging);
    unlink(log);
}

static void sample(fpvos_hud_in *in, void *ctx) { *in = *(const fpvos_hud_in *)ctx; }
static void settings(fpvos_hud_set *set) { *set = USUAL; }

static void test_thread(const char *dir) {
    char display[300], card[320], lock[320];
    fpvos_hud_in in = GOOD;
    snprintf(display, sizeof display, "%s/display", dir);
    snprintf(card, sizeof card, "%s/%s", dir, TG_FILE_OVERLAY);
    snprintf(lock, sizeof lock, "%s/%s", dir, TG_FILE_OVERLAY_LOCK);
    fpvos_hud_start(dir, sample, &in, settings); /* no such directory: nothing happens */
    fpvos_hud_leave();
    fpvos_hud_stop();
    assert(mkdir(display, 0755) == 0);
    put(card, "of one that crashed");
    const int other = open(lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    assert(other >= 0 && flock(other, LOCK_EX) == 0);
    fpvos_hud_start(dir, sample, &in, settings);
    usleep(300000);
    struct stat st;
    assert(stat(card, &st) == 0 && st.st_size < 100); /* the lock is another's */
    close(other);
    for (int i = 0; i < 50 && (stat(card, &st) != 0 || st.st_size < 1000); i++) usleep(20000);
    assert(st.st_size > 1000);
    fpvos_hud_leave();
    fpvos_hud_stop();
    assert(stat(card, &st) != 0 && !fpvos_hud_battery_known());
    const int after = open(lock, O_RDWR | O_CLOEXEC);
    assert(after >= 0 && flock(after, LOCK_EX | LOCK_NB) == 0); /* given back */
    close(after);
    unlink(lock);
    rmdir(display);
}

/* run/fpvos/front as a home screen writes it, `ago` ms old */
static void front(const char *path, int ago) {
    char text[80], next[330];
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    snprintf(text, sizeof text, "readings=1\nsigns=0\nat=%lld\n", (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000 - ago);
    snprintf(next, sizeof next, "%s.new", path);
    put(next, text);
    assert(rename(next, path) == 0);
}
static int is_free(int fd) { return flock(fd, LOCK_EX | LOCK_NB) == 0; }

/* While a home screen has a strip of its own ours is not there, and does not hold what that one needs. It is back when that one is gone */
static void test_yields(const char *dir) {
    char display[300], card[320], lock[320], ours[300], says[320];
    fpvos_hud_in in = GOOD;
    struct stat st;
    snprintf(display, sizeof display, "%s/display", dir);
    snprintf(card, sizeof card, "%s/%s", dir, TG_FILE_OVERLAY);
    snprintf(lock, sizeof lock, "%s/%s", dir, TG_FILE_OVERLAY_LOCK);
    snprintf(says, sizeof says, "%s/fpvos/" TG_FPVOS_FRONT_FILE, dir);
    snprintf(ours, sizeof ours, "%s/fpvos", dir);
    assert(mkdir(display, 0755) == 0 && mkdir(ours, 0755) == 0);
    const int home = open(lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    assert(home >= 0);
    front(says, 0);
    fpvos_hud_start(dir, sample, &in, settings); /* Home was first */
    usleep(500000);
    assert(stat(card, &st) != 0 && is_free(home) && !fpvos_hud_battery_known());
    assert(flock(home, LOCK_UN) == 0 && unlink(says) == 0);
    for (int i = 0; i < 50 && stat(card, &st) != 0; i++) usleep(20000);
    assert(stat(card, &st) == 0 && !is_free(home)); /* none there: ours */
    front(says, 0);
    for (int i = 0; i < 50 && !is_free(home); i++) usleep(20000);
    assert(is_free(home) && stat(card, &st) != 0); /* it began later, as on 2026-12-31: ours goes at once */
    put(card, "Home's");
    usleep(500000);
    assert(stat(card, &st) == 0 && st.st_size == 6); /* and leaves that one's alone */
    assert(unlink(card) == 0 && flock(home, LOCK_UN) == 0);
    front(says, 2400); /* it hangs */
    for (int i = 0; i < 50 && stat(card, &st) != 0; i++) usleep(20000);
    assert(stat(card, &st) == 0 && !is_free(home));
    fpvos_hud_stop();
    assert(stat(card, &st) != 0 && is_free(home));
    close(home);
    unlink(says);
    rmdir(ours);
    unlink(lock);
    rmdir(display);
}

static void picture(const char *path) {
    static const fpvos_hud_set SETS[] = { { FPVOS_HUD_CENTER, FPVOS_HUD_TOP, FPVOS_HUD_MEDIUM }, { FPVOS_HUD_LEFT, FPVOS_HUD_TOP, FPVOS_HUD_MEDIUM },
                                          { FPVOS_HUD_RIGHT, FPVOS_HUD_BOTTOM, FPVOS_HUD_XLARGE } };
    enum { W = 900, H = 520 };
    static uint8_t out[W * H * 3];
    memset(out, 90, sizeof out);
    int at = 10;
    for (int i = 0; i < 5; i++) {
        hud_shown shown = { 0 };
        g3h_params_t p;
        fpvos_hud_in in = GOOD;
        if (i == 3) in.video = 0;
        if (i == 4) in.quality = 50, in.ants = 11u, in.levels = LEVELS(-76, -80, -72, -88);
        hud_params(&in, &SETS[i < 3 ? i : 0], &shown, &p);
        p.batt_pct = i == 4 ? 14 : 87;
        g3h_update_cache(&cache, &p);
        for (int y = 0; y < cache.main_h; y++) for (int x = 0; x < cache.main_w && x + 10 < W; x++) {
            const uint32_t v = cache.main_px[y * cache.main_w + x];
            uint8_t *o = &out[((at + y) * W + x + 10) * 3];
            for (int k = 0; k < 3; k++) o[k] = (uint8_t)((v >> (16 - 8 * k) & 255u) + o[k] * (255u - (v >> 24)) / 255u);
        }
        at += cache.main_h + 15;
        assert(at < H);
    }
    FILE *f = fopen(path, "wb");
    assert(f);
    fprintf(f, "P6\n%d %d\n255\n", W, H);
    assert(fwrite(out, sizeof out, 1, f) == 1 && fclose(f) == 0);
}

int main(int argc, char **argv) {
    char dir[] = "/tmp/fpvos-hud-XXXXXX";
    assert(mkdtemp(dir));
    test_levels();
    test_params();
    test_places();
    test_file(dir);
    test_battery(dir);
    test_thread(dir);
    test_yields(dir);
    assert(rmdir(dir) == 0);
    if (argc > 1) picture(argv[1]);
    printf("fpvos_hud_test: ok\n");
    return 0;
}
