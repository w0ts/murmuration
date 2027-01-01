// SPDX-License-Identifier: AGPL-3.0-or-later
#include "../view/settings.c"
#include "../view/beside_once.h"
#include "../view/picture.c"
#include "../view/fm_cvbs_demod.c"
#include "../view/sharp.c"
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)

static analog_settings_t from(const char *text) {
    char path[] = "/tmp/tg-settings-XXXXXX";
    const int fd = mkstemp(path);
    if (write(fd, text, strlen(text)) != (ssize_t)strlen(text)) abort();
    close(fd);
    analog_settings_t s;
    settings_read(path, &s);
    unlink(path);
    return s;
}

/* A field of one grey, then the same a little brighter: the temporal filter pulls the second towards the first */
static int second_field(int temporal) {
    static calm_t m;
    static field_t f;
    analog_settings_t s = from(temporal ? "temporal_filter=1\n" : "temporal_filter=0\n");
    int despike = 1, steady = 0, lowpass = 0, follow = 0, fly = 1, grain = 0;
    settings_apply(&s, &despike, &steady, &g_calm, &lowpass, &follow, &fly, &g_hold_lost, &grain, &g_sharp);
    memset(&m, 0, sizeof m);
    memset(&f, 0, sizeof f);
    f.h = 240;
    memset(f.y, 100, sizeof f.y);
    memset(f.c, 128, sizeof f.c);
    field_calm(&m, &f, 0, f.h);
    memset(f.y, 104, sizeof f.y);
    field_calm(&m, &f, 0, f.h);
    return f.y[100][300];
}

/* One sample far outside its neighbours: the click filter replaces it */
static int click(int on) {
    static fm_cvbs_demod_t d;
    analog_settings_t s = from(on ? "click_filter=Single samples\n" : "click_filter=Off\n");
    int calm = 1, lowpass = 0, follow = 0, hold = 1, grain = 0;
    memset(&d, 0, sizeof d);
    settings_apply(&s, &d.despike, &d.steady_black, &calm, &lowpass, &follow, &d.flywheel, &hold, &grain, &g_sharp);
    int16_t x[9] = { 0, 100, 0, -100, 20000, -100, 0, 100, 0 };
    despike_q13(&d, x, 8, NULL);
    return x[4];
}

/* A 0 that the bench has left is dropped once, all else stays, and a later one counts */
static void beside_left_off(void) {
    char dir[] = "/tmp/tg-once-XXXXXX", path[64], got[256];
    if (!mkdtemp(dir)) abort();
    snprintf(path, sizeof path, "%s/analog.conf", dir);
#define PUT(text) do { FILE *f = fopen(path, "w"); if (!f || fputs(text, f) < 0 || fclose(f)) abort(); } while (0)
#define HAS(text) do { FILE *f = fopen(path, "r"); size_t n = f ? fread(got, 1, sizeof got - 1, f) : 0; if (f) fclose(f); got[n] = 0; CHECK(!strcmp(got, text)); } while (0)
    analog_settings_t s;
    PUT("bandwidth=20 MHz\nscan_beside=0\nxscan_beside=0\nscan_beside=01\nscan_direct=0\nscan_beside=0\r\ngrain_filter=1");
    CHECK(beside_once(dir, "analog.conf") == 1);
    HAS("bandwidth=20 MHz\nxscan_beside=0\nscan_beside=01\nscan_direct=0\ngrain_filter=1");
    PUT("antennas=Two combined\nscan_beside=0\n");
    CHECK(beside_once(dir, "analog.conf") == 0);        /* the way back */
    settings_read(path, &s); CHECK(!s.scan_beside);
    char mark[80]; snprintf(mark, sizeof mark, "%s/scan_beside.once", dir);
    CHECK(unlink(mark) == 0);
    CHECK(beside_once(dir, "analog.conf") == 1);
    settings_read(path, &s); CHECK(s.scan_beside == SCAN_BESIDE_ON && s.combine == 1);
    /* 1 stays, and a goggles without settings gets the mark, too, and no file */
    unlink(mark); PUT("scan_beside=1\n"); CHECK(beside_once(dir, "analog.conf") == 0); HAS("scan_beside=1\n");
    unlink(mark); unlink(path); CHECK(beside_once(dir, "analog.conf") == 0 && access(path, F_OK) != 0 && access(mark, F_OK) == 0);
    /* somebody else has the settings: not touched, and done at the next start */
    unlink(mark); PUT("scan_beside=0\n");
    char lock[80]; snprintf(lock, sizeof lock, "%s/.lock", dir);
    const int fd = open(lock, O_RDONLY | O_CREAT, 0644);
    CHECK(fd >= 0 && flock(fd, LOCK_EX) == 0);
    CHECK(beside_once(dir, "analog.conf") == -1 && access(mark, F_OK) != 0); HAS("scan_beside=0\n");
    close(fd);
    CHECK(beside_once(dir, "analog.conf") == 1); HAS("");
    unlink(mark); unlink(lock); unlink(path); CHECK(rmdir(dir) == 0);
}

/* The switch and its level, whatever order they are in. An older version reads the switch alone, as it always did, and what it writes
 * there counts here */
static void levels(void) {
    static const struct { const char *text; int noise, grain, sharp; } T[] = {
        { "", 2, 0, 2 },
        { "temporal_filter=0\ngrain_filter=0\n", 0, 0, 2 },
        { "temporal_filter=1\ngrain_filter=1\n", 2, 2, 2 },
        { "noise_level=High\ngrain_level=High\n", 3, 0, 2 },
        { "noise_level=Low\ntemporal_filter=1\ngrain_filter=1\ngrain_level=Low\n", 1, 1, 2 },
        { "temporal_filter=0\nnoise_level=High\ngrain_level=High\ngrain_filter=1\nsharpness=4\n", 0, 3, 4 },
        { "noise_level=x\ngrain_filter=1\ngrain_level=3\nsharpness=0\n", 2, 2, 0 },
        { "sharpness=5\n", 2, 0, 2 }, { "sharpness=-1\n", 2, 0, 2 }, { "sharpness=12\n", 2, 0, 2 }, { "sharpness=\n", 2, 0, 2 },
    };
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) {
        const analog_settings_t s = from(T[i].text);
        if (s.temporal != T[i].noise || s.grain != T[i].grain || s.sharpness != T[i].sharp) { fails++; printf("FAIL levels %zu: %d %d %d\n", i, s.temporal, s.grain, s.sharpness); }
    }
}

#define HEAD "boot=b1\nsource=analog\nchannel=R5\ndrone=1\n"
/* run/radio/drone with this text, as the viewer on R5 reads it in this boot */
static int drone_read(const char *text, size_t n, const char *boot, const char *me, const char *channel, char out[RADIO_DRONE_MAX]) {
    char path[] = "/tmp/tg-drone-XXXXXX";
    const int fd = mkstemp(path);
    if (write(fd, text, n) != (ssize_t)n) abort();
    close(fd);
    const int is = radio_drone_load(path, boot, me, channel, out);
    unlink(path);
    CHECK(is || !out[0]);
    return is;
}

/* Only a whole one, for this receiver, this channel, and since the goggles are on */
static void drone_file(void) {
    static const char all[] = HEAD "bandwidth=10 MHz\nend=1\n";
    char out[RADIO_DRONE_MAX], big[2 * RADIO_DRONE_MAX];
    const size_t n = sizeof all - 1;
    CHECK(drone_read(all, n, "b1", "analog", "R5", out) && !strcmp(out, all));
    CHECK(!drone_read(all, n, "b2", "analog", "R5", out) && !drone_read(all, n, "", "analog", "R5", out));
    CHECK(!drone_read(all, n, "b1", "fpvos", "R5", out) && !drone_read(all, n, "b1", "analog", "R6", out) && !drone_read(all, n, "b1", "analog", "R", out));
    for (size_t k = 0; k < n; k++) CHECK(!drone_read(all, k, "b1", "analog", "R5", out));
    CHECK(!drone_read(all, sizeof all, "b1", "analog", "R5", out));                 /* a 0 at its end */
    memset(big, '\n', sizeof big);
    memcpy(big, HEAD, sizeof HEAD - 1);
    for (size_t k = RADIO_DRONE_MAX - 1; k < sizeof big; k += 400) {                /* as long as can be, and longer */
        memcpy(big + k - 7, "\nend=1\n", 7);
        CHECK(drone_read(big, k, "b1", "analog", "R5", out) == (k < RADIO_DRONE_MAX));
    }
    CHECK(!radio_drone_load("/nonexistent/drone", "b1", "analog", "R5", out) && !out[0]);
    srand(5);
    for (int i = 0; i < 20000; i++) {                                               /* anything: no more than its room, and no crash */
        const size_t k = (size_t)(rand() % 200);
        for (size_t j = 0; j < k; j++) big[j] = (char)(rand() % 256);
        analog_settings_t s;
        tone_set_t t;
        memcpy(big + k, "\0", 1);
        int wide = -1;
        settings_read_drone("/nonexistent", big, &wide, &s);
        (void)settings_drone_tone(big, &t);
        CHECK(s.wide == 0 || s.wide == 1);
    }
}

/* The drone's over the file's, one by one */
static void of_the_drone(void) {
    char path[] = "/tmp/tg-settings-XXXXXX";
    static const char text[] = "bandwidth=20 MHz\nsharpness=1\ntemporal_filter=1\nnoise_level=Low\ngrain_level=High\nantennas=Best one\n";
    const int fd = mkstemp(path);
    if (write(fd, text, sizeof text - 1) != (ssize_t)sizeof text - 1) abort();
    close(fd);
    analog_settings_t file, s;
    settings_read(path, &file);
    CHECK(file.wide == 1 && file.sharpness == 1 && file.temporal == 1 && file.grain == 0);
    settings_read_drone(path, HEAD "bandwidth=10 MHz\nsharpness=4\nnoise_level=High\ngrain_filter=1\ncross_colour=1\nend=1\n", NULL, &s);
    CHECK(s.wide == 0 && s.sharpness == 4 && s.temporal == 3 && s.grain == 3 && s.cross_colour == 1 && s.combine == file.combine);
    settings_read_drone(path, HEAD "temporal_filter=0\nend=1\n", NULL, &s);
    CHECK(s.temporal == 0 && s.wide == 1 && s.sharpness == 1);
    /* a value that cannot be: the file's, for that one alone. What a drone cannot keep is not read */
    static const char *const bad[] = { "bandwidth=40 MHz", "bandwidth=20", "bandwidth=", "sharpness=5", "sharpness=22", "sharpness=-1", "temporal_filter=2", "temporal_filter=",
                                       "noise_level=low", "grain_filter=on", "cross_colour=11", "antennas=Two combined", "picture_shape=16:9", "early_start=1", "bandwidth=20 MHz and a value that is far too long" };
    for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) {
        char one[300];
        settings_read_drone(path, NULL, NULL, &file);
        file.steady_black = 1;
        snprintf(one, sizeof one, HEAD "%s\n%s\nend=1\n", bad[i], strncmp(bad[i], "sharpness", 9) ? "sharpness=3" : "noise_level=High");
        settings_read_drone(path, one, NULL, &s);
        CHECK(strncmp(bad[i], "sharpness", 9) ? s.sharpness == 3 : s.temporal == 3);
        s.sharpness = file.sharpness, s.temporal = file.temporal;
        CHECK(!memcmp(&s, &file, sizeof s));
    }
    /* the bandwidth of a run: the file goes or breaks, and it stays; the filters are the file's again */
    int wide = -1;
    settings_read_drone(path, NULL, &wide, &s); CHECK(s.wide == 1 && wide == -1);
    settings_read_drone(path, HEAD "bandwidth=10 MHz\nsharpness=4\nend=1\n", &wide, &s); CHECK(s.wide == 0 && s.sharpness == 4);
    settings_read_drone(path, NULL, &wide, &s); CHECK(s.wide == 0 && s.sharpness == 1);
    settings_read_drone(path, HEAD "sharpness=4\nend=1\n", &wide, &s); CHECK(s.wide == 1);        /* it says that the drone has none */
    settings_read_drone(path, NULL, &wide, &s); CHECK(s.wide == 1);
    unlink(path);
    tone_set_t t = { 9, 9, 9 };
    CHECK(settings_drone_tone(HEAD "tones=0 2 -10\nend=1\n", &t) && t.bright == 0 && t.contrast == 2 && t.colour == -10);
    static const char *const none[] = { "", "tones=\n", "tones=1 2\n", "tones=1 2 3 4\n", "tones=11 0 0\n", "tones=0 0 -11\n", "tones=a b c\n", "tones=1  2 3\n", "tones=99999999999999999999 0 0\n", "stones=1 2 3\n" };
    for (size_t i = 0; i < sizeof none / sizeof none[0]; i++) CHECK(!settings_drone_tone(none[i], &t) && t.contrast == 2);
}

int main(void) {
    levels();
    drone_file();
    of_the_drone();
    beside_left_off();
    analog_settings_t s;
    settings_read("/nonexistent/analog.conf", &s);
    CHECK(s.wide == TG_TUNE_WIDE_DEFAULT && s.combine == TG_ANTS_DEFAULT && s.click_filter == CVBS_CLICK_IMPULSES && s.temporal == 2 && s.shape == PIC_SHAPE_43);
    CHECK(s.channel_filter == 1 && s.steady_black == 1 && s.flywheel == 1 && s.hold_lost == 1 && s.weak_picture == 1);
    CHECK(s.weak_recovery == 0);        /* not tried on the goggles yet */
    CHECK(s.grain == 0);             /* ours: off until it was tried on a weak signal on the goggles */
    CHECK(s.hud_side == 3 && s.hud_vpos == 2 && s.hud_size == 1);
    CHECK(s.cp_offload == TG_CAPS_CP);
    CHECK(s.cross_colour == 0);
    s = from("cross_colour=1\n");
    CHECK(s.cross_colour == 1);
    s = from("");
    CHECK(s.burst_filter == 0);
    s = from("burst_filter=1\n");
    CHECK(s.burst_filter == 1 && s.weak_recovery == 0);
    s = from("");
    CHECK(s.early_start == 0);
    s = from("early_start=1\n");
    CHECK(s.early_start == 1);
    /* both scanners: off as delivered. What is stored is read, but view.c starts none while SCAN_BESIDE_ON is 0 */
    CHECK(!SCAN_BESIDE_ON && !s.scan_beside && !s.scan_direct);
    s = from("scan_beside=0\n");
    CHECK(!s.scan_beside);
    s = from("scan_beside=\nscan_direct=3\n");
    CHECK(!s.scan_beside && !s.scan_direct);
    s = from("scan_beside=10\nscan_direct=11\n");
    CHECK(!s.scan_beside && !s.scan_direct);
    s = from("scan_beside=1\nscan_direct=2\n");
    CHECK(s.scan_beside == 1 && s.scan_direct == 2);
    s = from("cp_offload=0\n");
    CHECK(s.cp_offload == 0);
    s = from("record_fields=1\nbandwidth=20 MHz\nclick_filter=Off\ntemporal_filter=0\n");
    CHECK(s.wide == 1 && s.click_filter == 0 && s.temporal == 0 && s.combine == TG_ANTS_DEFAULT);
    CHECK(s.shape == PIC_SHAPE_43);
    s = from("picture_shape=16:9\n");
    CHECK(s.shape == PIC_SHAPE_169);
    s = from("picture_shape=Native 2x\n");
    CHECK(s.shape == PIC_SHAPE_2X);
    s = from("picture_shape=Small\n");
    CHECK(s.shape == PIC_SHAPE_SMALL);
    s = from("picture_shape=4:3\n");
    CHECK(s.shape == PIC_SHAPE_43);
    s = from("picture_shape=2:1\n");
    CHECK(s.shape == PIC_SHAPE_43);
    s = from("bandwidth=20 MHz\nantennas=Two combined\n");
    CHECK(s.wide == 1 && s.combine == 1);
    s = from("antennas=All four\n");
    CHECK(s.combine == TG_ANTS_ALL);
    s = from("antennas=Best one\n");
    CHECK(s.combine == 0);
    s = from("bandwidth=10 MHz\nclick_filter=Single samples\n");
    CHECK(s.wide == 0 && s.click_filter == 1 && s.temporal == 2);
    s = from("bandwidth=\nantennas=x\nclick_filter=x\n");
    CHECK(s.wide == TG_TUNE_WIDE_DEFAULT && s.combine == TG_ANTS_DEFAULT && s.click_filter == CVBS_CLICK_IMPULSES);

    /* the old 0/1 are not among click_filter's choices: the default, as Settings shows it */
    s = from("click_filter=0\n");
    CHECK(s.click_filter == CVBS_CLICK_IMPULSES);
    s = from("click_filter=1\n");
    CHECK(s.click_filter == CVBS_CLICK_IMPULSES);

    /* click_filter's third choice and the switches (on unless set off) */
    CHECK(s.channel_filter == 1 && s.steady_black == 1);
    s = from("channel_filter=0\nsteady_black=0\nsync_flywheel=0\nhold_lost_lines=0\nweak_picture=0\n");
    CHECK(s.channel_filter == 0 && s.steady_black == 0 && s.flywheel == 0 && s.hold_lost == 0 && s.weak_picture == 0);
    s = from("grain_filter=1\n");
    CHECK(s.grain == 2 && s.temporal == 2 && s.sharpness == SHARP_AS_IS);
    s = from("click_filter=Phase impulses\nchannel_filter=1\nsteady_black=1\n");
    CHECK(s.click_filter == CVBS_CLICK_IMPULSES && s.channel_filter == 1 && s.steady_black == 1);
    s = from("click_filter=Off\n");
    CHECK(s.click_filter == CVBS_CLICK_OFF);
    s = from("click_filter=Single samples\n");
    CHECK(s.click_filter == CVBS_CLICK_SPIKES);
    {
        int despike = 0, steady = 0, calm = 1, lowpass = 0, follow = 0, fly = 0, hold = 0, grain = 0;
        s = from("click_filter=Phase impulses\nchannel_filter=1\nsteady_black=1\n");
        settings_apply(&s, &despike, &steady, &calm, &lowpass, &follow, &fly, &hold, &grain, &g_sharp);
        CHECK(despike == CVBS_CLICK_IMPULSES && steady == 1 && lowpass == 1 && fly == 1 && hold == 1 && grain == 0);
        s = from("sync_flywheel=0\nhold_lost_lines=0\n");
        settings_apply(&s, &despike, &steady, &calm, &lowpass, &follow, &fly, &hold, &grain, &g_sharp);
        CHECK(fly == 0 && hold == 0 && follow == 0);
        s = from("weak_recovery=1\n");
        settings_apply(&s, &despike, &steady, &calm, &lowpass, &follow, &fly, &hold, &grain, &g_sharp);
        CHECK(follow == 1 && grain == 0);
        s = from("grain_filter=1\n");
        settings_apply(&s, &despike, &steady, &calm, &lowpass, &follow, &fly, &hold, &grain, &g_sharp);
        CHECK(grain == 2 && calm == 2 && g_sharp == SHARP_AS_IS);
    }

    const int mixed = second_field(1), plain = second_field(0);
    CHECK(mixed < 104 && mixed >= 100);
    CHECK(plain == 104);

    CHECK(click(1) != 20000);
    CHECK(click(0) == 20000);

    s = from("hud_side=Center\nhud_vpos=Middle\n");
    CHECK(s.hud_side == 3 && s.hud_vpos == 1);
    s = from("hud_side=Left\nhud_vpos=Top\n");
    CHECK(s.hud_side == 1 && s.hud_vpos == 2);

    if (fails) return 1;
    puts("settings: ok");
    return 0;
}
