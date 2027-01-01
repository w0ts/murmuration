/*
 * The fpvOS UI's thread as it runs in a receiver, with buttons of our own and no screen: who has the buttons, and what is shown.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <fcntl.h>
int ui_test_open(const char *path, int flags, ...);
#define open ui_test_open
#include "../service/fpvos_ui.c"
#undef open

#include <assert.h>
#include <stdarg.h>
#include <sys/file.h>
#include <sys/stat.h>

static char g_dir[64], g_setting[16] = "fpvOS\n";
static int g_btn[2][2];         /* event0 and event3 */
static int g_shown, g_keys, g_does, g_layer;    /* atomic */
static int g_stuck;            /* atomic: the layer does not come back */
static uint32_t g_ink;          /* atomic: pixels of the last picture that are not empty */

int ui_test_open(const char *path, int flags, ...) {
    if (!strcmp(path, "/dev/input/" TG_KEY_OK_DEV)) return dup(g_btn[0][0]);
    if (!strcmp(path, "/dev/input/" TG_KEY_UP_DEV)) return dup(g_btn[1][0]);
    va_list a;
    va_start(a, flags);
    const int mode = flags & O_CREAT ? va_arg(a, int) : 0;
    va_end(a);
    return open(path, flags, mode);
}

/* ---- what the UI calls ---- */
void fpvos_video_picture_size(int percent) { (void)percent; }
void fpvos_video_with_box(int wanted) { (void)wanted; }
void fpvos_video_show_ui(fpvos_video_out *v, int ui) { (void)v; __atomic_store_n(&g_shown, ui, __ATOMIC_SEQ_CST); }
void fpvos_video_claim_keys(fpvos_video_out *v, int keys) { (void)v; __atomic_store_n(&g_keys, keys, __ATOMIC_SEQ_CST); }
int fpvos_video_overlay_open(fpvos_video_out *v) { (void)v; return g_layer; }
int fpvos_video_overlay_show(fpvos_video_out *v, const uint32_t *argb) {
    uint32_t n = 0u;
    (void)v;
    for (size_t i = 0; i < (size_t)FPVOS_UI_HUD_W * FPVOS_UI_HUD_H; i++) n += argb[i] >> 24 != 0u;
    __atomic_store_n(&g_ink, n, __ATOMIC_SEQ_CST);
    while (__atomic_load_n(&g_stuck, __ATOMIC_SEQ_CST)) usleep(10000);
    return 0;
}
int fpvos_video_overlay_show_dirty(fpvos_video_out *v, const uint32_t *argb, const fpvos_ink *dirty) { (void)dirty; return fpvos_video_overlay_show(v, argb); }
void fpvos_video_stats(const fpvos_video_out *v, uint32_t *decoded, uint32_t *pushed, uint32_t *skipped, uint32_t *errors) {
    (void)v; (void)decoded; (void)pushed; (void)errors;
    if (skipped) *skipped = 0u;
}
void fpvos_video_rates(fpvos_video_out *v, double *a, double *b, double *c, double *d) { (void)v; *a = *b = *c = *d = 0.0; }
int fpvos_video_slot(fpvos_video_out *v, int on, int x, int y) { (void)v; (void)on; (void)x; (void)y; return 0; }
int fpvos_osd_link_tone(fpvos_osd_link *l, int tone) { (void)l; (void)tone; return 1; }
int fpvos_asset_dir(const char *probe, char *out, size_t cap) { (void)probe; snprintf(out, cap, "assets"); return 0; }
const char *fpvos_setting_text(const char *key, char *line, size_t cap) { snprintf(line, cap, "%s", strcmp(key, TG_FPVOS_UI_KEY) ? "" : g_setting); return line; }
int fpvos_setting_ui(void) { char line[16]; return fpvos_ui_wanted(fpvos_setting_text(TG_FPVOS_UI_KEY, line, sizeof line), TG_S2DSP_BOARD_N3); }
fpvos_air_want fpvos_setting_air(void) { return (fpvos_air_want){ .low_power = 1 }; }
int fpvos_setting_max_mcs(void) { return 13; }
int fpvos_setting_profile(void) { return 0; }
int fpvos_setting_sync(void) { return 0; }
int fpvos_setting_strips(void) { return 1; }
void fpvos_setting_air_set(int32_t want[FPVOS_SETS]) { memset(want, 0, sizeof *want * FPVOS_SETS); }
pid_t fpvos_setting_write(const char *const *pairs, int n) { (void)pairs; (void)n; return -1; }
static int g_files;
int fpvos_setting_file(const char *name, const char *text) { (void)name; (void)text; g_files++; return 0; }
static int noted(void) {
    char path[128];
    snprintf(path, sizeof path, "%s/" TG_FPVOS_UI_TRY_FILE, g_dir);
    return access(path, F_OK) == 0;
}
void fpvos_try_note(const char *name, const char *text) {
    char path[128];
    snprintf(path, sizeof path, "%s/%s", g_dir, name);
    if (!*text) (void)unlink(path);
    else close(open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0644));
}

static uint64_t g_last;         /* atomic: the last picture */
static void sample(fpvos_ui_link *l, void *ctx) {
    (void)ctx;
    memset(l, 0, sizeof *l);
    l->last_video_us = __atomic_load_n(&g_last, __ATOMIC_SEQ_CST);
    l->linked = l->last_video_us != 0u;
    l->latency_ms = -1, l->mcs = 3, l->channel = 15, l->mhz = 5839, l->width_mhz = 20, l->quality = 90;
}
static void act(int what, void *ctx) { (void)ctx; __atomic_store_n(&g_does, what, __ATOMIC_SEQ_CST); }
static void latency(void *ctx) { (void)ctx; }

static void press(int dev, int code) {
    const struct input_event e = { .type = EV_KEY, .code = (uint16_t)code, .value = 1 };
    assert(write(g_btn[dev][1], &e, sizeof e) == (ssize_t)sizeof e);
    usleep(400000);
}
static int is(const int *what) { return __atomic_load_n(what, __ATOMIC_SEQ_CST); }
static void till(const int *what, int value) {
    for (int i = 0; is(what) != value; i++) {
        assert(i < 500);
        usleep(10000);
    }
}
/* The session's side of power and bandwidth: none here */
int fpvos_run_file(char *out, size_t cap, const char *name) { snprintf(out, cap, "%s/%s", g_dir, name); return 0; }
int fpvos_keep_open(fpvos_keep_words *w, const char *text) { (void)w; (void)text; return -1; }
fpvos_held_word fpvos_keep_held(const fpvos_keep_words *w) { (void)w; return (fpvos_held_word){ 0 }; }
void fpvos_keep_linked(const fpvos_keep_words *w, const uint8_t *air) { (void)w; (void)air; }
static fpvos_ours g_mine;
static fpvos_ui *begin(void) {
    const fpvos_ui_cfg cfg = { .video = (fpvos_video_out *)g_dir, .osd = (fpvos_osd_link *)g_dir, .data_dir = g_dir, .run_root = g_dir,
                               .sample = sample, .act = act, .latency = latency, .mine = &g_mine };
    return fpvos_ui_start(&cfg);
}

static void test_buttons(void) {
    fpvos_ui *ui = begin();
    assert(ui && !fpvos_ui_gone(ui));
    till(&g_keys, FPVOS_KEYS_OK);
    press(0, TG_KEY_OK_CODE);
    assert(is(&g_keys) == FPVOS_KEYS_MENU); /* alone: its own menu */
    fpvos_ui_others_keys(ui, 0);            /* nobody ever had them: nothing is different */
    usleep(300000);
    assert(is(&g_keys) == FPVOS_KEYS_MENU);
    fpvos_ui_others_keys(ui, 1);
    till(&g_keys, FPVOS_KEYS_NONE);
    press(0, TG_KEY_OK_CODE);
    press(1, TG_KEY_DOWN_CODE);
    press(0, TG_KEY_BACK_CODE);
    assert(is(&g_keys) == FPVOS_KEYS_NONE && is(&g_shown) == FPVOS_UI_UNSEEN && is(&g_does) == FPVOS_UI_DO_NOTHING);
    fpvos_ui_others_keys(ui, 0);            /* that program is gone: no menu, and BACK is the way out */
    till(&g_keys, FPVOS_KEYS_OK);
    press(0, TG_KEY_OK_CODE);
    assert(is(&g_keys) == FPVOS_KEYS_OK && is(&g_does) == FPVOS_UI_DO_NOTHING);
    press(0, TG_KEY_BACK_CODE);
    assert(is(&g_does) == FPVOS_UI_DO_STOP);
    fpvos_ui_stop(ui);
    __atomic_store_n(&g_does, 0, __ATOMIC_SEQ_CST);
}

/* A popup of another program is on DJI's layer: that is shown, and the HUD is not */
static void test_popup(void) {
    char path[128];
    snprintf(path, sizeof path, "%s/" TG_FILE_POPUP_LOCK, g_dir);
    const int lock = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    fpvos_ui *ui = begin();
    __atomic_store_n(&g_last, ui_now_us(), __ATOMIC_SEQ_CST);
    till(&g_shown, FPVOS_UI_UNSEEN);
    assert(flock(lock, LOCK_EX) == 0);
    till(&g_shown, FPVOS_UI_SHOWN);
    assert(flock(lock, LOCK_UN) == 0);
    till(&g_shown, FPVOS_UI_UNSEEN);
    fpvos_ui_stop(ui);
    close(lock);
    __atomic_store_n(&g_last, 0u, __ATOMIC_SEQ_CST);
}

/* A try that did not end well: not again until the setting was another one */
static void test_note(void) {
    fpvos_ui *ui = begin();
    assert(ui && noted());
    assert(fpvos_ui_stop(ui) == 0 && !noted()); /* it ended as it should */
    ui = begin();
    assert(ui && noted());
    for (int i = 0; noted(); i++) { /* it has drawn for a while */
        assert(i < 1500);
        usleep(10000);
    }
    assert(!fpvos_ui_gone(ui) && fpvos_ui_stop(ui) == 0);
    fpvos_try_note(TG_FPVOS_UI_TRY_FILE, "1\n"); /* the goggles went down with it */
    assert(!begin() && noted() && fpvos_ui_gone(NULL));
    memcpy(g_setting, "Automatic\n", 11);
    assert(!begin() && !noted());
    memcpy(g_setting, "fpvOS\n", 7);
    setenv(FPVOS_UI_ENV, "off", 1); /* the receiver crashed */
    assert(!begin());
    unsetenv(FPVOS_UI_ENV);
    g_layer = -1;
    assert(!begin() && !noted()); /* no layer: nothing went wrong with it */
    g_layer = 0;
}

/* The layer hangs with the idle screen on it */
static void test_hang(void) {
    __atomic_store_n(&g_last, 0u, __ATOMIC_SEQ_CST);
    fpvos_ui *ui = begin();
    usleep(500000);
    assert(fpvos_ui_hangs(ui, 0u, ui_now_us()) == FPVOS_UI_RUNS);
    __atomic_store_n(&g_stuck, 1, __ATOMIC_SEQ_CST);
    ui->screen_seq++; /* something to draw */
    __atomic_store_n(&g_last, 1u, __ATOMIC_SEQ_CST);
    for (int i = 0; fpvos_ui_hangs(ui, 0u, ui_now_us()) == FPVOS_UI_RUNS; i++) {
        assert(i < 1000);
        usleep(10000);
    }
    const uint64_t now = ui_now_us();
    assert(fpvos_ui_hangs(ui, 0u, now) == FPVOS_UI_STILL);              /* no picture that is hidden */
    assert(fpvos_ui_hangs(ui, now - 3000000u, now) == FPVOS_UI_STILL);  /* nor is there one now */
    assert(fpvos_ui_hangs(ui, now - 20000u, now) == FPVOS_UI_COVERS);
    assert(fpvos_ui_stop(ui) == -1 && noted());
    __atomic_store_n(&g_stuck, 0, __ATOMIC_SEQ_CST);
}

/* Armed or not, by the flight controller: only while it goes on saying so, and while the thread that reads it runs */
static void says_disarmed(fpvos_ui *ui, int osd) {
    static ar8030_osd_screen screen;
    if (osd) {
        memcpy(&screen.cell[5][10], "DISARMED", 8);
        fpvos_ui_osd(ui, &screen);
        return;
    }
    pthread_mutex_lock(&ui->mu);
    ui->parser.fc.heard |= FPVOS_UI_FC_MODE;
    ui->parser.fc.armed = 0;
    pthread_mutex_unlock(&ui->mu);
}
static int armed_after(fpvos_ui *ui, int ms) {
    usleep((useconds_t)ms * 1000u);
    return fpvos_ui_armed(ui);
}
static void test_armed(void) {
    fpvos_ui *ui = begin();
    __atomic_store_n(&g_last, ui_now_us(), __ATOMIC_SEQ_CST);
    assert(armed_after(ui, 1000) == -1);
    for (int osd = 0; osd < 2; osd++) {
        says_disarmed(ui, osd);
        assert(armed_after(ui, 1000) == 0);
        assert(armed_after(ui, 3000) == -1); /* it has stopped, and may be flying by now */
        says_disarmed(ui, osd);
        assert(armed_after(ui, 1000) == 0);
        if (!osd) assert(armed_after(ui, 3000) == -1);
    }
    __atomic_store_n(&ui->gone, 1, __ATOMIC_SEQ_CST); /* it cannot draw any more */
    assert(fpvos_ui_armed(ui) == -1);
    __atomic_store_n(&ui->gone, 0, __ATOMIC_SEQ_CST);
    says_disarmed(ui, 1);
    assert(armed_after(ui, 500) == 0);
    __atomic_store_n(&g_stuck, 1, __ATOMIC_SEQ_CST);
    ui->screen_seq++;
    __atomic_store_n(&g_last, 1u, __ATOMIC_SEQ_CST);
    for (int i = 0; i < 40; i++) says_disarmed(ui, 1), usleep(100000); /* that goes on, and nobody reads it */
    assert(fpvos_ui_armed(ui) == -1);
    __atomic_store_n(&g_stuck, 0, __ATOMIC_SEQ_CST);
    fpvos_ui_stop(ui);
    __atomic_store_n(&g_last, 0u, __ATOMIC_SEQ_CST);
}

/* Bind stays shut while the last one may be flying out there, also when nothing said that it was armed */
static void test_bind(void) {
    static fpvos_ui ui;
    ui.cfg.data_dir = g_dir;
    ui.link.channel = 15;
    assert(!ui_world(&ui, 90000000u).bind_armed);
    ui.link.pair_no = 1;
    assert(ui_world(&ui, 90000000u).bind_armed);
    ui.link.linked = 1; /* the menu has another reason then */
    assert(!ui_world(&ui, 90000000u).bind_armed);
}

/* Power and bandwidth go to the session, never to a file, and come from there */
static void test_power(void) {
    static fpvos_ui ui;
    fpvos_ours_shown s;
    fpvos_ours_begin(&g_mine, 0, NULL, 100, 20);
    ui.cfg.data_dir = ui.cfg.run_root = g_dir, ui.cfg.mine = &g_mine;
    ui_held(&ui, 1000000u);
    ui_read_page(&ui);
    assert(ui.page.power == 100 && ui.page.width == 20 && ui_world(&ui, 1000000u).power == 100);
    ui.act = (fpvos_ui_menu_act){ .type = FPVOS_ACT_SEND, .cmd = FPVOS_UI_CMD_POWER, .len = 2, .data = { 25 }, .shown = 100 };
    ui.have_act = 1;
    ui_act(&ui);
    int32_t before[FPVOS_ROW_COUNT] = { [FPVOS_ROW_WIDTH] = 20 };
    ui.menu.want[FPVOS_ROW_WIDTH] = 10;
    ui_width(&ui, before[FPVOS_ROW_WIDTH], 1000000u);
    fpvos_ours_show(&g_mine, &s, 1000000u);
    assert(s.mw == 25 && s.mhz == 10 && !g_files);
}

int main(void) {
    char path[128];
    snprintf(g_dir, sizeof g_dir, "%s", "/tmp/fpvos_ui_XXXXXX");
    assert(mkdtemp(g_dir));
    snprintf(path, sizeof path, "%s/display", g_dir);
    assert(mkdir(path, 0755) == 0);
    snprintf(path, sizeof path, "%s/fpvos", g_dir);
    assert(mkdir(path, 0755) == 0);
    for (int i = 0; i < 2; i++) assert(pipe2(g_btn[i], O_NONBLOCK | O_CLOEXEC) == 0);
    test_bind();
    test_power();
    fpvos_ours_begin(&g_mine, 0, NULL, 25, 20);
    test_armed();
    test_buttons();
    test_popup();
    test_note();
    test_hang();
    puts("fpvos_ui_run_test: ok");
    return 0;
}
