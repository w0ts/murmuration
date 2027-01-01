/* Draws the HUD with made-up values over a made-up sky: preview FONT_DIR THEMES_DIR SCREENS_DIR (writes PPM). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "fpvos_ui_hud.h"
#include "fpvos_ui_stats.h"

static void put_osd(ar8030_osd_screen *o, int r, int c, const char *s) { memcpy(&o->cell[r][c], s, strlen(s)); }

/* over a made-up sky and ground */
static int write_ppm(const char *path, const uint32_t *px) {
    FILE *f = fopen(path, "wb");
    if (!f) return 1;
    fprintf(f, "P6\n%d %d\n255\n", FPVOS_UI_HUD_W, FPVOS_UI_HUD_H);
    for (int y = 0; y < FPVOS_UI_HUD_H; y++)
        for (int x = 0; x < FPVOS_UI_HUD_W; x++) {
            const uint32_t p = px[y * FPVOS_UI_HUD_W + x];
            const unsigned a = p >> 24;
            unsigned bg[3] = { 120, 170, 225 };
            if (y > 600 + x / 12) { bg[0] = 74; bg[1] = 128; bg[2] = 70; }
            for (int k = 0; k < 3; k++)
                fputc((int)((((p >> (16 - 8 * k)) & 255) * a + bg[k] * (255 - a)) / 255), f);
        }
    return fclose(f) != 0;
}

static int write_ppm_in(const char *dir, const char *name, const uint32_t *px) {
    char path[512];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    return write_ppm(path, px);
}

/* the screen with no picture, under the HUD */
static int idle(fpvos_ui_hud *h, uint32_t *px, const char *dir) {
    const fpvos_ui_hud_data none = fpvos_ui_hud_none();
    static const struct { const char *head, *tail, *name; int side, theme; } shot[] = {
        { "HD ", "Ready", "10-idle.ppm", -1, 0 },          { "Searching ", "CH 9", "11-searching.ppm", -1, 1 },
        { "", "", "12-pairing.ppm", 1, 4 },
        { "", "", "12b-bound.ppm", -1, 0 },
    };
    for (size_t i = 0; i < sizeof shot / sizeof *shot; i++) {
        fpvos_ui_hud_data d = none;
        d.menu_awake = shot[i].side >= 0; /* before the first link the panels come with the menu */
        fpvos_ui_hud_draw(h, px, &d, shot[i].theme, 90000000u + 1000000u * i);
        fpvos_ui_hud_draw(h, px, &d, shot[i].theme, 90500000u + 1000000u * i);
        fpvos_ui_hud_backdrop(h, px, shot[i].theme, 255, shot[i].side, shot[i].head, shot[i].tail);
        if (i == 2) fpvos_ui_hud_lock(h, px, shot[i].theme, 3.1f, -1, "BINDING", "Push the bind button on the air unit");
        if (i == 3) fpvos_ui_hud_lock(h, px, shot[i].theme, 3.1f, 0.8f, "BOUND", "1A:2B:3C:4D   saved");
        if (write_ppm_in(dir, shot[i].name, px)) return 1;
    }
    return 0;
}

/* the menu as its own logic has it, driven by buttons, with a made-up air unit */
static int menus(fpvos_ui_hud *h, uint32_t *px, const fpvos_ui_hud_data *d, const char *dir) {
    static const uint8_t ch[] = { 23, 24, 25, 15 };
    static const uint16_t mhz[] = { 5740, 5770, 5805, 5839 };
    static fpvos_ui_air air;
    fpvos_ui_menu m;
    fpvos_ui_menu_init(&m);
    fpvos_ui_menu_load(&m, "time_zone=America/Toronto\n");
    air.have_info = air.have_settings = 1;
    air.temp_c = 55;
    air.power = 25;
    snprintf(air.modes, sizeof air.modes, "1920x1080@60,1920x1080@50,1280x720@100,1280x720@90");
    const fpvos_ui_menu_world w = { .linked = 1, .can_send = 1, .channel = 15, .channels = ch, .mhz = mhz,
                                 .channel_count = 4, .width_mhz = 20, .air = &air };
    /* the keys pressed before each picture, and its name */
    static const struct { const char *keys, *name; } step[] = {
        { "O", "04-menu.ppm" },           { "lO", "05-goggle-hud.ppm" },  { "r", "05b-display.ppm" },
        { "r", "05c-dvr.ppm" },           { "r", "05d-alerts.ppm" },     { "r", "05e-system.ppm" },
        { "ddddd", "05f-where.ppm" },
        { "BBOrO", "07-air-video.ppm" },  { "Od", "07b-air-video-edit.ppm" }, { "Br", "08-air-radio.ppm" },
        { "r", "08b-air-serial.ppm" },    { "r", "09-air-info.ppm" },
    };
    for (size_t i = 0; i < sizeof step / sizeof *step; i++) {
        for (const char *k = step[i].keys; *k; k++)
            fpvos_ui_menu_key(&m, &w, *k == 'O' ? FPVOS_KEY_OK : *k == 'B' ? FPVOS_KEY_BACK : *k == 'l' ? FPVOS_KEY_LEFT
                           : *k == 'r' ? FPVOS_KEY_RIGHT : *k == 'u' ? FPVOS_KEY_UP : FPVOS_KEY_DOWN);
        static uint64_t at = 60000000u;
        fpvos_ui_hud_data md = *d;
        md.menu_awake = m.stage != FPVOS_UI_MENU_CLOSED;
        md.menu = (uint8_t)(m.stage == FPVOS_UI_MENU_CLOSED ? FPVOS_UI_HUD_MENU_SHUT
                            : m.stage == FPVOS_UI_MENU_PICK ? FPVOS_UI_HUD_MENU_PICKING : FPVOS_UI_HUD_MENU_UNFOLDED);
        md.menu_side = (uint8_t)m.side;
        for (int f = 0; f < 45; f++) fpvos_ui_hud_draw(h, px, &md, 0, at += 33000u); /* until the panels are at rest */
        fpvos_ui_hud_menu(h, px, &m, &w, 0);
        if (write_ppm_in(dir, step[i].name, px)) return 1;
    }
    { /* the channel band: RADIO > Channel, the cursor one to the right of the link */
        fpvos_ui_menu_row rows[FPVOS_UI_MENU_ROWS];
        const int n = fpvos_ui_menu_rows(&m, &w, FPVOS_TAB_RADIO, rows);
        m.side = 1, m.tab[1] = FPVOS_TAB_RADIO, m.stage = FPVOS_UI_MENU_BROWSE;
        for (int i = 0; i < n; i++)
            if (rows[i].id == FPVOS_ROW_CHANNEL) m.row = i;
        fpvos_ui_menu_key(&m, &w, FPVOS_KEY_OK);
        fpvos_ui_menu_key(&m, &w, FPVOS_KEY_LEFT);
        for (int f = 0; f < 45; f++) fpvos_ui_hud_draw(h, px, d, 0, 90000000u + (uint64_t)f * 33000u);
        fpvos_ui_hud_menu(h, px, &m, &w, 0);
        if (write_ppm_in(dir, "20-channel.ppm", px)) return 1;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    fpvos_ui_hud *h = fpvos_ui_hud_open(argv[1]);
    uint32_t *px = malloc(sizeof *px * FPVOS_UI_HUD_W * FPVOS_UI_HUD_H);
    static ar8030_osd_screen osd;
    static const char *other = "canopy_left_big: flight_timer\ncanopy_left_small: altitude\ncanopy_left_small2: link_quality\n"
                               "canopy_right_big: voltage\ncanopy_right_small: current\ncanopy_left_bar2: video\ncanopy_right_row1: flight\n";
    if (!h || !px) { fprintf(stderr, "no font\n"); return 1; }
    put_osd(&osd, 16, 23, "16.4V");
    put_osd(&osd, 17, 23, "ACRO");
    put_osd(&osd, 3, 24, "01:42");
    put_osd(&osd, 12, 2, "ALT 12M"); /* free of the panels: shown */
    put_osd(&osd, 17, 3, "1250MAH"); /* on the left panel: left out */
    put_osd(&osd, 17, 42, "LQ 99");   /* on the right panel: left out */
    fpvos_ui_hud_data d = fpvos_ui_hud_none();
    d.link_pct = 92, d.kbps = 7800, d.link_kbps = 11200, d.latency_ms = 26, d.fps = 60, d.pic_h = 720;
    d.air_temp_c = 42, d.air_mw = 25, d.goggles_temp_c = 38, d.goggles_pct = 85;
    d.channel = 15, d.mhz = 5839, d.width_mhz = 5;
    d.armed = 1, d.flight_s = 19, d.rec_s = 44;
    d.pack_mv = 15400, d.cells = 4, d.amps_ca = 510, d.sag_mv = 180;
    d.have_alt = 1, d.alt_m = 12, d.speed_kmh = 35, d.dist_m = 171;
    memcpy(d.mode, "ACRO", 5);
    { /* the Stats screen over ten seconds of made-up pictures */
        static fpvos_ui_stats st;
        static fpvos_ui_stats_view v;
        unsigned r = 1u, lost = 0u;
        for (int i = 0; i < 600; i++) {
            fpvos_ui_stats_frame f;
            memset(&f, 0, sizeof f);
            r = r * 1103515245u + 12345u;
            f.cap_us = 1000000u + (uint64_t)i * 16667u;
            f.t_us = f.cap_us + 30000u + (i % 97 == 50 ? 16667u : 0u);
            f.key = i % 60 == 0;
            f.stage[0] = 8.0f + (float)(r % 30u) / 10.0f + (f.key ? 6.0f : 0.0f);
            f.stage[1] = 5.0f + (float)(r >> 8 & 63u) / 10.0f + (i == 420 ? 30.0f : 0.0f);
            f.stage[2] = 6.0f + (float)(r >> 16 & 15u) / 10.0f;
            f.stage[3] = 4.0f + (float)(r >> 20 & 63u) / 10.0f;
            if (i == 200) lost += 2u;
            f.lost = lost;
            f.video_mbps = 9.0f + (float)(r >> 4 & 31u) / 10.0f - (i > 400 && i < 460 ? 6.0f : 0.0f);
            f.link_mbps = i > 400 && i < 460 ? 8.6f : 17.2f;
            f.mcs = i > 400 && i < 460 ? 3 : 5, f.bw = 4, f.freq_mhz = 5839, f.air_dbm = i < 300 ? 20.0f : 23.0f;
            f.dist_m = 40 + i / 3;
            fpvos_ui_stats_add(&st, &f);
        }
        fpvos_ui_stats_build(&st, 1000000u + 599u * 16667u + 30000u, 10, 16.667f, &v);
        v.screen_w = 1920, v.screen_h = 1080, v.screen_mode_hz = 60, v.screen_hz = 59.94f, v.refresh_ms = 1000.0f / 59.94f;
        v.vrx_temp_c = 46, v.vtx_temp_c = 62, v.video_h = 720;
        char path[512];
        fpvos_ui_stats_page(h, px, 0, &v, &v, 10);
        snprintf(path, sizeof path, "%s/stats.ppm", argv[2]);
        if (write_ppm(path, px)) return 1;
    }
    for (int th = 0; th < FPVOS_UI_HUD_THEMES; th++) {
        char path[512];
        fpvos_ui_hud_draw(h, px, &d, th, 10000000u);
        fpvos_ui_hud_draw(h, px, &d, th, 20000000u); /* past the link sweep */
        fpvos_ui_hud_osd(h, h, FPVOS_OSD_HD, px, &osd);
        snprintf(path, sizeof path, "%s/hud-%s.ppm", argv[2], fpvos_ui_hud_theme_name(th));
        if (write_ppm(path, px)) return 1;
    }
    fpvos_ui_hud_draw(h, px, &d, 0, 21000000u);
    fpvos_ui_hud_crosshair(px);
    if (write_ppm_in(argv[3], "02-hud.ppm", px)) return 1;
    d.link_pct = 20;
    d.kbps = 600;
    d.pack_mv = 13100;
    fpvos_ui_hud_draw(h, px, &d, 0, 22000000u);
    fpvos_ui_hud_draw(h, px, &d, 0, 22400000u); /* a lit half of the critical blink */
    if (write_ppm_in(argv[3], "03-hud-warning.ppm", px)) return 1;
    d.link_pct = 92;
    d.kbps = 7800;
    d.pack_mv = 16400;
    d.armed = 0, d.flight_s = -1, d.rec_s = -1;
    fpvos_ui_hud_draw(h, px, &d, 0, 30000000u);
    for (uint64_t t = 30100000u; t <= 40000000u; t += 100000u) fpvos_ui_hud_draw(h, px, &d, 0, t); /* the warning glow fades */
    if (write_ppm_in(argv[3], "03b-hud-disarmed.ppm", px)) return 1;
    d.armed = 1;
    fpvos_ui_hud_draw(h, px, &d, 0, 50000000u);
    fpvos_ui_hud_draw(h, px, &d, 0, 50450000u); /* half way through the arm wipe */
    if (write_ppm_in(argv[3], "03c-hud-arming.ppm", px)) return 1;
    d.link_pct = -1;
    for (uint64_t t = 51000000u; t <= 56000000u; t += 500000u) fpvos_ui_hud_draw(h, px, &d, 0, t);
    if (write_ppm_in(argv[3], "03d-hud-idle.ppm", px)) return 1;
    d.link_pct = 92, d.flight_s = 19, d.rec_s = 44;
    fpvos_ui_hud_draw(h, px, &d, 0, 57000000u);
    /* placed, sized, with the clock, the debug line and the pack's voltage */
    d.pack_volts = 1, d.quiet_rec = 1;
    fpvos_ui_hud_place(h, 10, 8, 8);
    fpvos_ui_hud_draw(h, px, &d, 0, 58000000u);
    fpvos_ui_hud_corner(h, px, 0, "14:05", "CPU 23%   MEM 812/1900 MB   60 FPS");
    if (write_ppm_in(argv[3], "13-placed.ppm", px)) return 1;
    fpvos_ui_hud_place(h, 20, 20, 12);
    fpvos_ui_hud_draw(h, px, &d, 0, 58500000u);
    if (write_ppm_in(argv[3], "14-placed-max.ppm", px)) return 1;
    fpvos_ui_hud_place(h, 0, 0, 10);
    d.pack_volts = 0, d.quiet_rec = 0;
    d.debug = 1, d.rec_stream = 1, d.camera_off = 1;
    fpvos_ui_hud_draw(h, px, &d, 0, 59000000u);
    fpvos_ui_hud_corner(h, px, 0, "14:05", "");
    if (write_ppm_in(argv[3], "15-stream-rec-hot.ppm", px)) return 1;
    d.rec_s = -1, d.camera_off = 0;
    snprintf(d.rec_why, sizeof d.rec_why, "CARD FULL");
    fpvos_ui_hud_draw(h, px, &d, 0, 61000000u);
    if (write_ppm_in(argv[3], "16-rec-failed.ppm", px)) return 1;
    d.rec_why[0] = 0, d.rec_s = 44, d.debug = 0, d.rec_stream = 0;
    fpvos_ui_hud_layout(h, other); /* other fields in the spots, as a settings file would have them */
    fpvos_ui_hud_draw(h, px, &d, 0, 62000000u);
    if (write_ppm_in(argv[3], "17-layout.ppm", px)) return 1;
    fpvos_ui_hud_layout(h, "");
    d.style = 1, d.mcs = 8, d.pic_w = 1280, d.pic_h = 720;
    fpvos_ui_hud_draw(h, px, &d, 0, 63000000u);
    if (write_ppm_in(argv[3], "18-arena.ppm", px)) return 1;
    d.style = 2;
    fpvos_ui_hud_draw(h, px, &d, 0, 64000000u);
    if (write_ppm_in(argv[3], "19-arena-full.ppm", px)) return 1;
    d.style = 0;
    if (menus(h, px, &d, argv[3])) return 1;
    fpvos_ui_hud *fresh = fpvos_ui_hud_open(argv[1]); /* one that has never had a link */
    if (!fresh || idle(fresh, px, argv[3])) return 1;
    fpvos_ui_hud_close(fresh);
    free(px);
    fpvos_ui_hud_close(h);
    return 0;
}
