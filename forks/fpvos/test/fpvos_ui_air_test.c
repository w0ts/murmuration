/*
 * fpvos_ui_air_test.c - what the HUD and menu read of the air unit and its flight controller.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_ui_air.h"

/* the air unit's info message, whole and cut over two packets */
static void test_info(void) {
    static fpvos_ui_parser p;
    static const char text[] = "model=BETAFPV P1 Air\nmodes=1920x1080@60,1280x720@90\n";
    uint8_t m[7 + sizeof text - 1] = { 0xfe, 0xa5, 0, 0, (uint8_t)((sizeof text - 1) << 4), (uint8_t)((sizeof text - 1) >> 4), 0x50 };
    memcpy(m + 7, text, sizeof text - 1);
    fpvos_ui_air_init(&p);
    (void)fpvos_ui_air_push(&p, m, sizeof m);
    assert(p.air.models == 1 && !strcmp(p.air.model, "BETAFPV P1 Air"));
    assert(!strcmp(p.air.modes, "1920x1080@60,1280x720@90"));
    fpvos_ui_air_init(&p);
    (void)fpvos_ui_air_push(&p, m, 20u);
    assert(!p.air.modes[0]);
    (void)fpvos_ui_air_push(&p, m + 20, sizeof m - 20);
    assert(!strcmp(p.air.modes, "1920x1080@60,1280x720@90"));
    fpvos_ui_air_init(&p); /* the rest never came: the next message is read as usual */
    (void)fpvos_ui_air_push(&p, m, 20u);
    (void)fpvos_ui_air_push(&p, m, sizeof m);
    assert(!strcmp(p.air.modes, "1920x1080@60,1280x720@90"));
}

/* the flight controller's answers, MSP v1 in one packet of the air unit's MSP stream */
static void fc_say(fpvos_ui_parser *p, uint8_t func, const uint8_t *d, uint8_t n) {
    uint8_t m[7 + 6 + 64 + 5] = { 0xfe, 0xa5, 0, 0, 0, 0, 2, '$', 'M', '>' };
    const size_t len = 7u + n; /* the type byte counts */
    assert(n <= 64);
    m[4] = (uint8_t)(len << 4), m[5] = (uint8_t)(len >> 4);
    m[10] = n, m[11] = func;
    memcpy(m + 12, d, n);
    uint8_t sum = n ^ func;
    for (int i = 0; i < n; i++) sum ^= d[i];
    m[12 + n] = sum;
    (void)fpvos_ui_air_push(p, m, 18u + n);
}

static void test_fc(void) {
    static fpvos_ui_parser p;
    fpvos_ui_air_init(&p);
    const uint8_t batt[11] = { 4, 0, 0, 154, 0, 0, 0xfe, 0x01, 0, 0x04, 0x06 }; /* 5.10 A, 15.40 V */
    fc_say(&p, 130, batt, sizeof batt);
    assert(p.fc.heard == FPVOS_UI_FC_BATT && p.fc.cells == 4 && p.fc.pack_mv == 15400 && p.fc.amps_ca == 510);

    const uint8_t boxes[3] = { 0, 1, 2 }; /* ARM, ANGLE, HORIZON */
    uint8_t status[11] = { 0 };
    fc_say(&p, 119, boxes, sizeof boxes);
    status[6] = 1;
    fc_say(&p, 101, status, sizeof status);
    assert(p.fc.armed == 1 && strcmp(p.fc.mode, "ACRO") == 0);
    status[6] = 2;
    fc_say(&p, 101, status, sizeof status);
    assert(p.fc.armed == 0 && strcmp(p.fc.mode, "ANGL") == 0);

    const uint8_t home[5] = { 171, 0, 0, 0, 1 }, alt[6] = { 0xb0, 0x04, 0, 0, 0, 0 };
    fc_say(&p, 107, home, sizeof home);
    fc_say(&p, 109, alt, sizeof alt);
    assert(p.fc.dist_m == 171 && p.fc.alt_dm == 120);
    assert(p.fc.heard == (FPVOS_UI_FC_BATT | FPVOS_UI_FC_MODE | FPVOS_UI_FC_HOME | FPVOS_UI_FC_ALT));
}

/* As the air unit sends the flight controller's bytes: at most 172 a message, after the type byte, which the length
 * counts; then a 0 and the checksum. A message of the flight controller's runs on into the next one. */
static void air_say(fpvos_ui_parser *p, const uint8_t *d, size_t n) {
    for (size_t at = 0; at < n;) {
        uint8_t m[7 + 172 + 5] = { 0xfe, 0xa5, 0, 0, 0, 0, 2 };
        const size_t k = n - at < 172u ? n - at : 172u, len = k + 1u;
        m[4] = (uint8_t)(len << 4), m[5] = (uint8_t)(len >> 4);
        memcpy(m + 7, d + at, k);
        memset(m + 8 + k, 0x5a, 4);
        (void)fpvos_ui_air_push(p, m, 11u + len);
        at += k;
    }
}

static uint8_t dvb_s2(const uint8_t *d, size_t n) {
    uint8_t c = 0;
    while (n--) {
        c ^= *d++;
        for (int b = 0; b < 8; b++) c = (uint8_t)(c & 0x80u ? (c << 1) ^ 0xd5 : c << 1);
    }
    return c;
}

/* a screen longer than one message counts as the flight controller's serial data, and leaves its figures alone */
static void test_long_screen(void) {
    static fpvos_ui_parser p;
    static uint8_t m[8 + 3 + 18 * 24 + 1];
    fpvos_ui_air_init(&p);
    size_t n = 8u;
    m[0] = '$', m[1] = 'X', m[2] = '>', m[3] = 0, m[4] = 182, m[5] = 0;
    m[n++] = 0x35, m[n++] = 1, m[n++] = 0;
    for (int r = 0; r < 18; r++) {
        m[n++] = 24, m[n++] = (uint8_t)r, m[n++] = 3, m[n++] = 0;
        memset(m + n, 'A' + r, 20);
        n += 20;
    }
    m[6] = (uint8_t)(n - 8u), m[7] = (uint8_t)((n - 8u) >> 8);
    m[n] = dvb_s2(m + 3, n - 3u);
    n++;
    for (int i = 0; i < 2; i++) air_say(&p, m, n);
    assert(p.air.serial_bytes == 2u * n && p.air.serial_frames == 2u && !p.fc.heard);
}

static void say(ar8030_osd_screen *s, int r, int c, const char *text) {
    for (; *text; text++) s->cell[r][c++] = (uint8_t)*text;
}

static void test_figures(void) {
    static ar8030_osd_screen s;
    fpvos_ui_figures f = fpvos_ui_osd_read(&s);
    assert(f.volt_mv == -1 && f.amps_ca == -1 && f.rc_lq == -1);
    say(&s, 1, 2, "3.80\x06");
    say(&s, 2, 2, "7.61\x06");
    say(&s, 3, 3, "1.29\x9a");
    say(&s, 4, 40, "\x7b" "2:100");
    f = fpvos_ui_osd_read(&s);
    assert(f.volt_mv == 7610 && f.amps_ca == 129 && f.rc_lq == 100);
    say(&s, 4, 40, "\x7b" "87   ");
    assert(fpvos_ui_osd_read(&s).rc_lq == 87);
}

int main(void) {
    test_figures();
    test_info();
    test_fc();
    test_long_screen();
    printf("fpvos_ui_air_test: ok\n");
    return 0;
}
