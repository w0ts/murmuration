/*
 * fpvos_air_set_test.c — the settings of the air unit's camera and encoder: what mod.json offers is understood, each is sent once, and how it goes out.
 *
 * Run from the root of the repository: it reads mod.json.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_air_set.h"
#include "fpvos_link.h"

static fpvos_air_set s;
static ar8030_air_report r;
static int32_t want[FPVOS_SETS];
static const uint8_t k_air[4] = { 1, 2, 3, 4 }, k_other[4] = { 1, 2, 3, 5 };

static void nothing(void) { for (int i = 0; i < FPVOS_SETS; i++) want[i] = s.told.value[i]; }

static void fresh(uint32_t has, uint32_t run) {
    memset(&s, 0, sizeof s);
    fpvos_told_none(&s.told);
    r = (ar8030_air_report){ .has = has, .run = run, .infos = 5u };
    nothing();
}

static int step(const uint8_t air[4], int linked, int armed) { return fpvos_air_set_step(&s, want, &r, air, linked, armed); }

/* A link begins, and the air unit says what it is */
static void link_up(const uint8_t air[4]) {
    assert(step(air, 0, 0) == -1);
    assert(step(air, 1, 0) == -1); /* that was from before the link */
    r.infos++;
}

static void test_options(void) {
    static char text[65536];
    FILE *f = fopen("docs/bench-settings.json", "r");
    assert(f);
    text[fread(text, 1, sizeof text - 1u, f)] = 0;
    fclose(f);
    for (int i = 0; i < FPVOS_SETS; i++) {
        char key[64];
        snprintf(key, sizeof key, "\"%s\": {", k_fpvos_set[i].key);
        const char *at = strstr(text, key), *o = at ? strstr(at, "\"options\": [") : NULL, *end = o ? strchr(o, ']') : NULL;
        assert(end);
        char usual[64];
        const char *d = strstr(at, "\"default\": \"") + 12;
        assert(d < o);
        snprintf(usual, sizeof usual, "%.*s", (int)(strchr(d, '"') - d), d);
        assert(fpvos_choice_parse(k_fpvos_set[i].choices, usual, FPVOS_SET_NONE) == k_fpvos_set[i].usual);
        int known = 0;
        for (o = strchr(o, '[') + 1; o < end;) {
            const char *a = strchr(o, '"') + 1, *b = strchr(a, '"');
            char label[64];
            snprintf(label, sizeof label, "%.*s\n", (int)(b - a), a);
            assert(fpvos_choice_parse(k_fpvos_set[i].choices, label, FPVOS_SET_NONE) != FPVOS_SET_NONE);
            known++;
            o = b + 1;
            while (o < end && *o != '"') o++;
        }
        for (const fpvos_choice *c = k_fpvos_set[i].choices; c->label; c++) known--;
        assert(!known);
    }
}

static void test_once(void) {
    fresh(0xffffffffu, 7u);
    link_up(k_air);
    for (int i = 0; i < 5; i++) assert(step(k_air, 1, 0) == -1);  /* none */
    want[FPVOS_SET_EV] = 3;
    want[FPVOS_SET_KBPS] = 6000;
    assert(step(k_air, 1, 0) == FPVOS_SET_EV && step(k_air, 1, 0) == FPVOS_SET_KBPS && step(k_air, 1, 0) == -1);
    want[FPVOS_SET_EV] = 0;                                       /* changed */
    assert(step(k_air, 1, 0) == FPVOS_SET_EV && step(k_air, 1, 0) == -1);
    link_up(k_air);                                               /* the link was lost, the air unit not */
    assert(step(k_air, 1, 0) == -1);
    fresh(0xffffffffu, 7u);                                       /* a new air unit gets all of them */
    for (int i = 0; i < FPVOS_SETS; i++) want[i] = k_fpvos_set[i].usual;
    link_up(k_air);
    for (int i = 0; i < FPVOS_SETS; i++) assert(step(k_air, 1, 0) == i);
    assert(step(k_air, 1, 0) == -1);
}

static void test_restart(void) {
    fresh(0xffffffffu, 7u);
    want[FPVOS_SET_ROTATE] = 1;
    want[FPVOS_SET_EXPOSURE] = 2000;
    link_up(k_air);
    assert(step(k_air, 1, 1) == FPVOS_SET_EXPOSURE && step(k_air, 1, 1) == -1);   /* armed: not turned */
    assert(step(k_air, 1, 0) == FPVOS_SET_ROTATE && step(k_air, 1, 0) == -1);
    char text[320];
    assert(fpvos_told_text(&s.told, text, sizeof text) == 0);
    fresh(0xffffffffu, 7u);                                       /* another receiver goes on from what is kept */
    want[FPVOS_SET_ROTATE] = 1;
    want[FPVOS_SET_EXPOSURE] = 2000;
    fpvos_told_read(&s.told, text);
    link_up(k_air);
    assert(step(k_air, 1, 0) == -1);
    r.run = 8u;                                                   /* the air unit started anew: all but the turning */
    link_up(k_air);
    assert(step(k_air, 1, 0) == FPVOS_SET_EXPOSURE && step(k_air, 1, 0) == -1);
    r.run = 9u;                                                   /* so fast that the link never counted as gone */
    assert(step(k_air, 1, 0) == FPVOS_SET_EXPOSURE && step(k_air, 1, 0) == -1);
    link_up(k_other);                                             /* another one: all */
    assert(step(k_other, 1, 0) == FPVOS_SET_ROTATE && step(k_other, 1, 0) == FPVOS_SET_EXPOSURE && step(k_other, 1, 0) == -1);
    r.run = 0u;                                                   /* one that does not say when it started: at each link */
    link_up(k_other);
    assert(step(k_other, 1, 0) == FPVOS_SET_EXPOSURE);
    link_up(k_other);
    assert(step(k_other, 1, 0) == FPVOS_SET_EXPOSURE && step(k_other, 1, 0) == -1);
    static const char *const bad[] = { "", "x", "01020304 7", "01020304 7 1 2 3", NULL };
    for (int i = 0; bad[i]; i++) {
        fpvos_told t, none;
        fpvos_told_none(&none);
        fpvos_told_read(&t, bad[i]);
        assert(!memcmp(&t, &none, sizeof t));
    }
}

static void test_has(void) {
    fresh(AR8030_CAM_WB, 7u);
    for (int i = 0; i < FPVOS_SETS; i++) want[i] = 0;
    want[FPVOS_SET_WB] = -1;
    link_up(k_air);
    assert(step(k_air, 1, 0) == FPVOS_SET_KBPS && step(k_air, 1, 0) == FPVOS_SET_STRATEGY && step(k_air, 1, 0) == -1);
    want[FPVOS_SET_WB] = 5500;
    assert(step(k_air, 1, 0) == FPVOS_SET_WB);
    r.has |= AR8030_CAM_WB_LOCK;
    want[FPVOS_SET_WB] = -1;
    assert(step(k_air, 1, 0) == FPVOS_SET_WB && step(k_air, 1, 0) == -1);
}

static void test_data(void) {
    uint8_t d[4];
    assert(fpvos_set_data(FPVOS_SET_EV, -7, d) == 4u && !memcmp(d, "\xf9\xff\xff\xff", 4));
    assert(fpvos_set_data(FPVOS_SET_KBPS, 40000, d) == 4u && !memcmp(d, "\x40\x9c\x00\x00", 4));
    assert(fpvos_set_data(FPVOS_SET_FOCUS, 2, d) == 2u && d[0] == 0 && d[1] == 2);
    assert(fpvos_set_data(FPVOS_SET_FLICKER, 50, d) == 1u && d[0] == 50);
}

/* The packets in which a command with this content goes out */
static int count(fpvos_link *l, uint8_t cmd, const uint8_t *pay, size_t n) {
    int found = 0;
    for (int k = 0; k < 20; k++) {
        uint8_t seq, p[FPVOS_REPLY_PACKET_MAX], ctl[7];
        const size_t len = fpvos_link_next(l, &seq, p, ctl);
        for (size_t i = 0; i + 7u + n <= len; i++)
            if (p[i] == 0xfeu && p[i + 1] == 0xa5u && p[i + 6] == cmd && !memcmp(p + i + 7, pay, n)) { found++; break; }
    }
    return found;
}

static void test_link(void) {
    static const uint8_t khz[6] = { 0, 0, 0x10, 0x0b, 0x58, 0 }; /* 5770000 */
    fpvos_link l;
    fpvos_link_init(&l, k_other, 15, 0, 9);
    memcpy(l.air, k_air, 4);
    l.have_air = 1;
    assert(!fpvos_link_commands(&l));
    static const int list[4] = { 5770000, 5740000, 5805000, 5839000 };
    static const uint8_t four[16] = { 0x10, 0x0b, 0x58, 0, 0xe0, 0x95, 0x57, 0, 0xc8, 0x93, 0x58, 0, 0x98, 0x18, 0x59, 0 };
    static const uint8_t hop[6] = { 1, 0, 0x10, 0x0b, 0x58, 0 };
    fpvos_link_ask_channels(&l, list, 1);
    assert(fpvos_link_commands(&l));
    const fpvos_link always = fpvos_link_always(&l);
    assert(!fpvos_link_commands(&always));
    assert(count(&l, 0x29, khz + 2, 4) == (int)FPVOS_LINK_REPEAT && !fpvos_link_commands(&l));
    const uint8_t no = l.set_no;
    fpvos_link_ask_move(&l, 5770000u, 0);
    assert(l.set_no != no && count(&l, 0x21, khz, 6) == (int)FPVOS_LINK_REPEAT);
    fpvos_link_ask_channels(&l, list, 4);
    assert(count(&l, 0x29, four, 16) == (int)FPVOS_LINK_REPEAT);
    fpvos_link_ask_move(&l, 5770000u, 1);
    assert(count(&l, 0x21, hop, 6) == (int)FPVOS_LINK_REPEAT);
}

int main(void) {
    test_options();
    test_once();
    test_restart();
    test_has();
    test_data();
    test_link();
    puts("fpvos_air_set_test: OK");
    return 0;
}
