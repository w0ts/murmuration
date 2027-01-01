/*
 * fpvos_front_test.c — another program's word (run/fpvos/front), and the readings it gets.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <stdlib.h>
#include <string.h>

#include "fpvos_front.h"
#include "fpvos_readings.h"

static int any(fpvos_front f) { return f.readings || f.signs || f.battery || f.rec || f.recorder || f.keys || f.again; }

static void front(void) {
    const char *all = "readings=1\nsigns=1\nbattery=1\nrec=1\nrecorder=1\nkeys=1\nat=5000\n";
    fpvos_front f = fpvos_front_of(all, 5000);
    assert(f.readings && f.signs && f.battery && f.rec && f.recorder && f.keys);
    assert(any(fpvos_front_of(all, 5000 + FPVOS_FRONT_OLD_MS - 1)));
    assert(!any(fpvos_front_of(all, 5000 + FPVOS_FRONT_OLD_MS))); /* it hangs, or is gone */
    assert(!any(fpvos_front_of(all, 4999)));                      /* of the start before */
    f = fpvos_front_of("signs=1\nrecorder=0\nat=5000\n", 5001);
    assert(f.signs && !f.readings && !f.battery && !f.rec && !f.recorder);
    f = fpvos_front_of("recorder=1\nat=5000\n", 5001); /* is not rec */
    assert(f.recorder && !f.rec);
    /* cut short, or something else */
    for (size_t n = 0; n < strlen(all); n++) {
        char cut[80];
        snprintf(cut, sizeof cut, "%.*s", (int)n, all);
        assert(!any(fpvos_front_of(cut, 5000)));
    }
    assert(!any(fpvos_front_of("signs=1\nat=\n", 0)) && !any(fpvos_front_of("signs=1\nat=x\n", 0)) && !any(fpvos_front_of("signs=12\nat=5\n", 5)));

    char dir[] = "/tmp/fpvos_front_XXXXXX", path[64], text[64];
    assert(mkdtemp(dir));
    snprintf(path, sizeof path, "%s/front", dir);
    assert(!any(fpvos_front_read(path)));
    int64_t since = 0;
    fpvos_front again = fpvos_front_of("again=1\nat=1000\n", 1000);
    assert(again.again && fpvos_front_keeps(&again, &since, 5) && since == 5 && fpvos_front_keeps(&again, &since, 4 + FPVOS_FRONT_AGAIN_MS));
    assert(!fpvos_front_keeps(&again, &since, 5 + FPVOS_FRONT_AGAIN_MS) && since == 5); /* nobody came */
    since = 0;
    again.again = 0;
    assert(!fpvos_front_keeps(&again, &since, 5) && !since);
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    static const struct { const char *say; int s; uint64_t off_ms; } k_osd[] = {
        { "", 0, 3500 }, { "osd=3\n", 3, 3500 }, { "osd=10\n", 10, 10500 }, { "osd=off\n", -1, 0 }, { "osd=1\n", 0, 3500 }, { "osd=5x\n", 0, 3500 }, { "osd=\n", 0, 3500 }, { "osd=99\n", 0, 3500 },
    };
    for (size_t i = 0; i < sizeof k_osd / sizeof k_osd[0]; i++) {
        snprintf(text, sizeof text, "%sat=5000\n", k_osd[i].say);
        const fpvos_front o = fpvos_front_of(text, 5000);
        const uint64_t at = 9000000u, ms = k_osd[i].off_ms;
        assert(o.osd_s == k_osd[i].s && !fpvos_osd_is_old(&o, 0u, at) && !fpvos_osd_is_old(&o, at, at - 1u));
        assert(ms ? !fpvos_osd_is_old(&o, at, at + ms * 1000u - 1u) && fpvos_osd_is_old(&o, at, at + ms * 1000u) : !fpvos_osd_is_old(&o, at, at * 1000u));
    }
    snprintf(text, sizeof text, "signs=1\nat=%lld\n", (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000);
    FILE *h = fopen(path, "w");
    assert(h && fputs(text, h) >= 0 && fclose(h) == 0);
    assert(fpvos_front_read(path).signs);
    assert(unlink(path) == 0 && rmdir(dir) == 0);
}

#define N FPVOS_READ_NONE
static void readings(void) {
    char text[FPVOS_READ_TEXT];
    fpvos_readings r = { .channel = 15, .mhz = 5839, .width = N, .mcs = N, .quality = N, .kbps = N, .fps = N, .latency = N, .armed = N, .fc_armed = N, .power = N, .air_temp = N, .ants = 15 };
    assert(fpvos_readings_text(text, sizeof text, &r, 7000) == strlen(text));
    assert(!strcmp(text, "linked=0\nchannel=15\nmhz=5839\nants=15\nat=7000\n")); /* what is not known is not there */
    r = (fpvos_readings){ .linked = 1, .pairing = 1, .channel = 149, .mhz = 5745, .width = 20, .mcs = -1, .quality = 97, .kbps = 24310, .fps = 60, .latency = 28,
                          .armed = 0, .fc_armed = 1, .power = 200, .air_temp = 62, .ants = 3, .levels = (128u - 61u) << 16 | (128u - 70u), .video_width = 1920, .video_height = 1080,
                          .video_fps = 60, .last_ms = 6990, .screen_hz = 59.94, .hud = 1, .model = "A\nat=1", .warn = "Goggles hot (78 C): low power" };
    assert(fpvos_readings_text(text, sizeof text, &r, 7000) == strlen(text));
    assert(!strcmp(text, "linked=1\npairing=1\nchannel=149\nmhz=5745\nwidth=20\nmcs=-1\nants=3\nlevels=-70,-,-61,-\nquality=97\nkbps=24310\nfps=60\nlatency=28\n"
                         "picture=1920x1080@60\nlast=6990\nscreen=59.940\narmed=0\nfc_armed=1\npower=200\nair_temp=62\nmodel=A at=1\nwarn=Goggles hot (78 C): low power\nhud=1\nat=7000\n"));
    for (size_t cap = 0; cap <= strlen(text); cap++) { /* whole or not at all */
        char small[FPVOS_READ_TEXT];
        assert(!fpvos_readings_text(small, cap, &r, 7000));
    }
    /* the longest there can be */
    char model[32], warn[64];
    memset(model, 'm', sizeof model - 1), model[sizeof model - 1] = 0;
    memset(warn, 'w', sizeof warn - 1), warn[sizeof warn - 1] = 0;
    const int low = -2000000000;
    r = (fpvos_readings){ 1, 1, 1, low, low, low, low, low, low, low, low, low, low, low, low, ~0u, 0x01010101u, ~0u, ~0u, ~0u, INT64_MIN, 1e6, model, warn };
    assert(fpvos_readings_text(text, sizeof text, &r, INT64_MIN));
}

static void letters(void) {
    static ar8030_osd_screen s;
    static uint8_t out[FPVOS_LETTERS_MOST];
    s.cell[0][0] = 'A', s.attr[0][0] = 0x82, s.cell[AR8030_OSD_ROWS - 1][AR8030_OSD_COLS - 1] = 0xff;
    const char *head = "at=7000 cols=53 rows=20\n";
    const size_t n = fpvos_letters_text(out, &s, 7000), h = strlen(head);
    assert(n == h + 2u * 53u * 20u && !memcmp(out, head, h));
    assert(out[h] == 'A' && out[h + 1] == 2 && out[n - 2] == 0xff && out[n - 1] == 0);
}

int main(void) {
    front();
    readings();
    letters();
    printf("fpvos_front_test: ok\n");
    return 0;
}
