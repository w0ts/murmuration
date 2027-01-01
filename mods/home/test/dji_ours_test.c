/* DJI's link as one more receiver: dji_ours.c between Home's files and a made-up DJI. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "dji_ours.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)
#define RUN RADIO_ROOT "/run/radio/"

typedef struct { void *class; int value; } object;
typedef struct { void *class; int opacity, n; void *views[6]; } group;
extern object DeviceVTgDebug, DeviceVTgSignalQuality, DeviceFlycontrolgOsdBatteryPush, DeviceMiscgGlassBattery, DeviceDisplaygBrightness, DeviceFanControlgState, DeviceDisplaygHDRSwitch;
extern group dji_rate, dji_signal, dji_battery, dji_warning, dji_osd, dji_root;
extern int dji_refuses, dji_sent;
extern unsigned dji_heard;
void _ZN19MediaServiceManager31onLiveviewDisplayLatencyChangedEPvj(void *self, unsigned us);

static const char *g_strip = "1";
static int g_overlay = 1;
static int cfg(const char *mod, const char *key, char *out, int cap) {
    (void)mod;
    return snprintf(out, (size_t)cap, "%s", !strcmp(key, "dji_strip") ? g_strip : "0");
}
static int overlay(void) { return g_overlay; }
static const tg_display_api DISPLAY = { .overlay_shown = overlay };
static const void *service(const char *name, int version) { return !strcmp(name, "display") && version <= 3 ? &DISPLAY : NULL; }
static void say(char level, const char *id, const char *f, ...) {
    va_list a;
    va_start(a, f);
    (void)level;
    printf("%s: ", id);
    vprintf(f, a);
    puts("");
    va_end(a);
}

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static char g_text[512];
static const char *said(const char *name) {
    char path[300];
    snprintf(path, sizeof path, RUN "%s", name);
    if (radio_read(path, g_text, sizeof g_text) < 0) g_text[0] = 0;
    return g_text;
}
static int64_t of(const char *name, const char *key) { return ours_number(said(name), key, -99); }

static void put(const char *name, const char *f, long long now) {
    char path[300], text[256];
    snprintf(path, sizeof path, RUN "%s", name);
    snprintf(text, sizeof text, f, now);
    CHECK(radio_text_store(path, text) == 0);
}
/* One look of DJI's UI, one round of ours, and again: what each says has arrived then */
static void rounds(int linked, int type, int64_t now) {
    for (int i = 0; i < 2; i++) { dji_ours_look(&dji_root, linked, type, now); dji_ours_step("b1", now); }
    dji_ours_look(&dji_root, linked, type, now);
}
static int hidden(void) { return (dji_rate.opacity == 0) | (dji_signal.opacity == 0) << 1 | (dji_battery.opacity == 0) << 2; }

/* The link goes and comes: what the strip is told */
static void lost(int type, int64_t now) {
    CHECK(radio_text_store(RADIO_BOOT_ID, "b1\n") == 0);
    dji_ours_look(&dji_root, 0, type, now);
    put("signs", "source=other\nat=%lld\n", now);
    rounds(0, type, now + 1000);
    CHECK(strstr(said("signs"), "source=dji\nlost=") && of("signs", "lost") == now && of("signs", "link") == -99 && hidden() == 0);
    g_overlay = 0;                                          /* one of DJI's menus is open */
    put("signs", "source=other\nat=%lld\n", now);
    rounds(0, type, now + 3000);
    CHECK(strstr(said("signs"), "other"));
    g_overlay = 1;
    rounds(0, type, now + 7000);
    CHECK(of("signs", "lost") == now);                      /* still since the same moment */
    put("signs", "source=other\nat=%lld\n", now);
    rounds(0, type, now + OURS_LOST_MS + 1);
    CHECK(strstr(said("signs"), "other"));                  /* it was switched off, more likely */
    rounds(1, type, now + 40000);
    rounds(0, type, now + 41000);
    CHECK(strstr(said("signs"), "other"));                  /* a link that never settled is not lost */
    rounds(1, type, now + 50000);
    rounds(1, type, now + 50000 + OURS_SETTLE_MS);
    put("want", "boot=b1\nseq=%lld\nsource=analog\nup=1\nchannel=R5\nmhz=5806\n", 3);
    put("signs", "source=other\nat=%lld\n", now);
    rounds(0, type, now + 55000);
    CHECK(strstr(said("signs"), "other"));                  /* a receiver of ours has the radio */
    remove(RUN "want");
    rounds(0, type, now + 57000);
    CHECK(strstr(said("signs"), "other"));                  /* and has ended: DJI's link comes back, it was not lost */
}

/* DJI's UI without the function that sets the enhanced display: that wish does nothing, and the others go on */
static void without_enhanced(const tg_host *host, int64_t now) {
    static const struct { const char *wish, *key; int sent, is; } WISHES[] = {
        { "boot=b1\nseq=1\nuntil=%lld\nenhanced=1\n", "enhanced", 0, -1 }, { "boot=b1\nseq=2\nuntil=%lld\nbrightness=6\n", "brightness", 1, 6 },
        { "boot=b1\nseq=3\nuntil=%lld\nenhanced=0\n", "enhanced", 1, -1 }, { "boot=b1\nseq=4\nuntil=%lld\ndefog=1\n", "defog", 2, 1 },
    };
    DeviceDisplaygBrightness.value = 3;
    dji_ours_init(host);
    rounds(-1, 0, now);
    CHECK(of("dji_has", "brightness") == 3 && of("dji_has", "enhanced") == -1 && of("dji_has", "defog") == 0);
    for (int i = 0; i < 4; i++) {
        put("dji_wish", WISHES[i].wish, now + 1000);
        rounds(-1, 0, now); dji_ours_step("b1", now);
        CHECK(of("dji_has", "seq") == i + 1 && of("dji_has", WISHES[i].key) == WISHES[i].is && dji_sent == WISHES[i].sent && DeviceDisplaygHDRSwitch.value == 0);
    }
    CHECK(DeviceDisplaygBrightness.value == 6 && DeviceFanControlgState.value == 1);
}

int main(int argc, char **argv) {
    const tg_host host = { .mod_id = "home", .log = say, .cfg_get = cfg, .service_get = service };
    int64_t now = mono_ms();
    if (argc > 1 && !strcmp(argv[1], "without-enhanced")) {
        without_enhanced(&host, now);
        printf("dji_ours, without enhanced: %d checks, %d bad\n", g_n, g_bad);
        return g_bad != 0;
    }
    enum { MINI = 126, O4 = 140 };
    DeviceVTgDebug.value = 24310; DeviceVTgSignalQuality.value = 80; DeviceFlycontrolgOsdBatteryPush.value = 71; DeviceMiscgGlassBattery.value = 64;
    DeviceDisplaygBrightness.value = 3;
    dji_ours_init(&host);

    /* the strip: not before the link has settled */
    rounds(1, MINI, now);
    CHECK(!said("signs")[0]);
    _ZN19MediaServiceManager31onLiveviewDisplayLatencyChangedEPvj(NULL, 28400);
    CHECK(dji_heard == 28400);
    rounds(1, MINI, now + OURS_SETTLE_MS);
    CHECK(strstr(said("signs"), "source=dji\nlink=4\nkbps=24310\n") && of("signs", "aircraft") == 71);
    now += OURS_SETTLE_MS + 100;
    _ZN19MediaServiceManager31onLiveviewDisplayLatencyChangedEPvj(NULL, 28400);
    rounds(1, MINI, mono_ms() + OURS_SETTLE_MS + 50);
    CHECK(hidden() == 0);                                   /* nobody has said that it is on the screen */

    put("strip", "up=1\nbattery=1\nrecording=1\nbitrate=1\nlink=1\nat=%lld\n", now);
    rounds(1, MINI, now);
    CHECK(hidden() == 7 && dji_warning.opacity == 255 && dji_osd.opacity == 255);
    g_overlay = 0;                                          /* DJI's menu opens: DJI's own signs are back at once */
    dji_ours_look(&dji_root, 1, MINI, now);
    CHECK(hidden() == 0 && dji_signal.opacity == 200);
    g_overlay = 1;
    rounds(1, MINI, now);
    CHECK(hidden() == 7);
    for (int i = 1; i <= 4; i++) dji_ours_look(&dji_root, 1, MINI, now + i * OURS_HIDE_MS / 4);
    CHECK(hidden() == 0);                                   /* our own thread stands still: nothing stays hidden */
    rounds(1, MINI, now);
    CHECK(hidden() == 7);
    DeviceVTgSignalQuality.value = OURS_WEAK;               /* DJI's sign of the signal may warn */
    rounds(1, MINI, now);
    CHECK(hidden() == (OURS_BITRATE | OURS_BATTERY));
    DeviceVTgSignalQuality.value = 80;
    rounds(1, MINI, now);
    CHECK(hidden() == 7);
    dji_rate.opacity = 90;                                  /* DJI sets it meanwhile: hidden again, and that is what it gets back */
    dji_ours_look(&dji_root, 1, MINI, now);
    CHECK(hidden() == 7);
    DeviceMiscgGlassBattery.value = OURS_LOW;               /* DJI's battery sign warns */
    dji_ours_look(&dji_root, 1, MINI, now);
    CHECK(hidden() == (OURS_BITRATE | OURS_LINK) && dji_battery.opacity == 255);
    DeviceMiscgGlassBattery.value = 64;
    rounds(1, MINI, now + OURS_STRIP_MS);                   /* Home stands still */
    CHECK(hidden() == 0 && dji_rate.opacity == 90);
    put("strip", "up=1\nbattery=0\nbitrate=1\nlink=0\nat=%lld\n", now += 1300);
    rounds(1, MINI, now);
    CHECK(hidden() == OURS_BITRATE);                        /* only what the strip shows */
    DeviceVTgDebug.value = 0;
    rounds(1, MINI, now);
    CHECK(hidden() == 0 && of("signs", "kbps") == -99);     /* no value, no sign of ours: DJI's stays */
    DeviceVTgDebug.value = 8000;
    rounds(1, MINI, now);
    CHECK(hidden() == OURS_BITRATE);
    void *gone = dji_osd.views[0];                          /* DJI takes the view away: it is not touched any more */
    dji_osd.views[0] = &dji_warning;
    rounds(-1, MINI, now);
    CHECK(((group *)gone)->opacity == 0 && dji_warning.opacity == 255);
    dji_osd.views[0] = gone; dji_rate.opacity = 255;
    rounds(1, O4, now); rounds(1, O4, now += OURS_SETTLE_MS);
    CHECK(of("signs", "aircraft") == -99 && of("signs", "link") == 4);      /* an air unit has volts, not percent */
    lost(O4, now += 2000);

    /* brightness, enhanced display and defog: no setting turns them off, also not an old one */
    CHECK(of("dji_has", "brightness") == 3 && of("dji_has", "defog") == 0 && of("dji_has", "enhanced") == 0 && dji_sent == 0);
    put("dji_wish", "boot=b1\nseq=1\nuntil=%lld\nbrightness=6\n", now + 1000);
    rounds(1, MINI, now); dji_ours_step("b1", now);
    CHECK(of("dji_has", "brightness") == 6 && of("dji_has", "seq") == 1 && dji_sent == 1);
    rounds(1, MINI, now);
    CHECK(dji_sent == 1);                                   /* once */
    static const char *const BAD[] = { "boot=b1\nseq=2\nuntil=%lld\nbrightness=7\n", "boot=b1\nseq=3\nuntil=%lld\ndefog=2\n", "boot=b1\nseq=4\nuntil=%lld\nbrightness=1\ndefog=1\n",
                                       "boot=b0\nseq=5\nuntil=%lld\nbrightness=1\n", "boot=b1\nseq=6\nuntil=%lld9\nbrightness=1\n", "boot=b1\nseq=7\nuntil=%lld\nenhanced=2\n", "boot=b1\nseq=8\nuntil=%lld\nenhanced=1\nbrightness=1\n",
                                       "boot=b1\nseq=9\nuntil=%lld\nenhanced=1\ndefog=x\n", "boot=b1\nseq=10\nuntil=5\nbrightness=1\n", "" };
    for (size_t i = 0; i < sizeof BAD / sizeof *BAD; i++) { put("dji_wish", BAD[i], now + 1000); rounds(1, MINI, now); }
    CHECK(dji_sent == 1 && DeviceDisplaygBrightness.value == 6);
    dji_ours_step("b1", now);
    CHECK(of("dji_has", "seq") == 10);                      /* answered, so Home does not wait */
    put("dji_wish", "boot=b1\nseq=11\nuntil=%lld\ndefog=1\n", now + 1000);
    dji_refuses = 1;
    rounds(1, MINI, now); dji_ours_step("b1", now);
    CHECK(of("dji_has", "seq") == 11 && of("dji_has", "defog") == 0 && dji_sent == 2);       /* Home sees that it stayed as it was */
    dji_refuses = 0;
    put("dji_wish", "boot=b1\nseq=12\nuntil=%lld\nenhanced=1\n", now + 1000);
    rounds(-1, MINI, now); dji_ours_step("b1", now);        /* without any link, too */
    CHECK(of("dji_has", "seq") == 12 && of("dji_has", "enhanced") == 1 && of("dji_has", "brightness") == 5 && dji_sent == 3);
    DeviceDisplaygBrightness.value = 2;                     /* DJI changes it later: said again */
    rounds(-1, MINI, now); dji_ours_step("b1", now);
    CHECK(of("dji_has", "brightness") == 2);
    remove(RUN "dji_has");
    dji_ours_step("b1", now);
    CHECK(of("dji_has", "brightness") == 2);
    rounds(1, MINI, now);                                   /* the link is back */

    /* the strip is switched off: DJI's signs are back, also in the middle. The display is not part of that */
    put("strip", "up=1\nbattery=1\nbitrate=1\nlink=1\nat=%lld\n", now += OURS_SETTLE_MS);
    rounds(1, MINI, now);
    CHECK(hidden() == 7);
    g_strip = "0";
    dji_ours_changed();
    put("dji_wish", "boot=b1\nseq=13\nuntil=%lld\ndefog=1\n", now + 1000);
    rounds(1, MINI, now); dji_ours_step("b1", now);
    CHECK(hidden() == 0 && dji_sent == 4 && of("dji_has", "defog") == 1);

    /* the numbers alone */
    ours_latency l = ours_latency_add((ours_latency){ 0, 0 }, 40000, 1000);
    l = ours_latency_add(l, 80000, 1100);
    CHECK(ours_latency_ms(l, 1200) == 45 && ours_latency_ms(l, 1100 + OURS_LATENCY_MS) == -1);
    l = ours_latency_add(ours_latency_add(l, 0, 1200), 4000000000u, 1300);
    CHECK(l.us == 45000 && l.at == 1100);
    printf("dji_ours: %d checks, %d bad\n", g_n, g_bad);
    return g_bad != 0;
}
