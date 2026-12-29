/* One clean picture: clean.c between the files of core.display and Home and a made-up DJI. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "clean.h"
#include "clean_lib.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)
#define RUN RADIO_ROOT "/run/"
#define LINE RUN "display/gui_hide"
#define HELD RUN "display/gui_hidden"
#define PLAYER "4711 alpha=255 player keys=103,108,105,106,28,158\n"
#define VIEWER "4711 alpha=255 keys=103,108\n"

void DuNotificationViewCapsule_UpdateCaption(void *self, void *note);
void DuNotificationViewToast_PopUpWithNotification(void *self, void *note);
/* DJI's: the layer of notes looks at the newest one, through the functions that clean.c stands before */
void DuNotificationViewCapsule_onEvent(void *self, void *sender);
void DuNotificationViewToast_onEvent(void *self, void *sender);
__attribute__((visibility("default"))) void DuNotificationViewCapsule_onEvent(void *self, void *sender) { (void)sender; DuNotificationViewCapsule_UpdateCaption(self, capsule_note); }
__attribute__((visibility("default"))) void DuNotificationViewToast_onEvent(void *self, void *sender) { (void)sender; DuNotificationViewToast_PopUpWithNotification(self, toast_note); }

static int g_logs;
static void say(char level, const char *id, const char *f, ...) { (void)level; (void)id; (void)f; g_logs++; }

static int64_t g_now = 100000;
static void put(const char *path, const char *text) { CHECK(radio_text_store(path, text) == 0); }
static int g_records;
static void strip(int has_battery) {
    char t[96];
    snprintf(t, sizeof t, "up=1\nbattery=%d\nrecording=%d\nat=%lld\n", has_battery, g_records, (long long)g_now);
    put(RUN "radio/strip", t);
}
static void round_(int linked) { g_now += 250; clean_step(g_now); clean_look(&root, linked, g_now); }
static void wants(const char *source) {
    char t[128];
    snprintf(t, sizeof t, "boot=b1\nseq=3\nsource=%s\nup=1\nchannel=R5\nmhz=5806\n", source);
    put(RUN "radio/want", t);
}

static int stock(void) {
    return cross.opacity == 255 && mode.opacity == 255 && lines.opacity == 180 && frame.opacity == 255 && rate.opacity == 255 && port.opacity == 255 &&
           card_time.opacity == 255 && card_icon.opacity == 255 && no_storage.opacity == 255 && rec.opacity == 255 && card.opacity == 255 &&
           uav_card.opacity == 255 && signs.opacity == 255 && record.opacity == 255 && level_text.opacity == 255 && level_icon.opacity == 200 &&
           battery.opacity == 255 && osd.opacity == 255 && oa.opacity == 255 && oa_part.opacity == 255 && notes.opacity == 255 && root.opacity == 255 && icon.opacity == 77 && recorder.opacity == 255 && tips.opacity == 255 && tip.opacity == 255;
}
static int no_signs(void) { return !cross.opacity && !lines.opacity && !frame.opacity && !card_time.opacity && !card_icon.opacity && !no_storage.opacity; }
static int no_battery(void) { return !level_text.opacity && !level_icon.opacity; }
/* What the receivers hide and give back themselves is as it was */
static int receivers_own(void) {
    return mode.opacity == 255 && rate.opacity == 255 && port.opacity == 255 && card.opacity == 255 && uav_card.opacity == 255 && battery.opacity == 255 &&
           record.opacity == 255 && signs.opacity == 255 && rec.opacity == 255 && oa_part.opacity == 255 && icon.opacity == 77;
}
static int all_gone(void) { return !osd.opacity && !oa.opacity && receivers_own(); }

static void receiver(void) {
    put(LINE, VIEWER);
    put(HELD, "alpha=255\n");
    round_(0);
    CHECK(stock());                                     /* nobody asked for a receiver: another program's picture */
    wants("analog");
    round_(0);
    CHECK(no_signs() && !no_battery() && osd.opacity == 255 && oa.opacity == 255 && receivers_own());      /* no word of our strip: DJI's battery stays */
    strip(1);
    round_(0);
    CHECK(no_signs() && no_battery() && receivers_own());
    cross.opacity = 90;                                 /* DJI sets it: hidden again, and that is what comes back */
    round_(0);
    CHECK(no_signs());
    clean_look(&root, 1, g_now);                        /* a DJI aircraft: in the same look */
    CHECK(cross.opacity == 90);
    cross.opacity = 255;
    CHECK(stock());
    strip(1);
    round_(0);
    CHECK(no_signs() && no_battery());
    clean_look(&root, -1, g_now);
    CHECK(stock());                                     /* nobody knows whether one is there */
    round_(0);
    DeviceMiscgGlassBattery.percent = OURS_LOW;
    round_(0);
    CHECK(no_signs() && level_text.opacity == 255 && level_icon.opacity == 200);
    DeviceMiscgGlassBattery.percent = -1;
    round_(0);
    CHECK(level_text.opacity == 255);
    DeviceMiscgGlassBattery.percent = 99;
    strip(1);
    round_(0);
    CHECK(no_battery());
    for (int i = 0; i < 6; i++) round_(0);
    CHECK(no_signs() && !no_battery());                 /* Home's word is old */
    toast_note = &failed;
    DuNotificationViewToast_onEvent(&toast, &toast);
    CHECK(shown_note == &failed);                       /* the receivers see to the notes themselves */
    unlink(HELD);                                       /* it crashed: core.display takes this away, the line may stay */
    round_(0);
    CHECK(stock());
    unlink(LINE);
}

/* The recorder's sign goes only while ours shows the same, and never where the receiver sees to it itself */
static void recorders_sign(void) {
    put(LINE, VIEWER);
    put(HELD, "alpha=255\n");
    wants("analog");
    strip(1);
    round_(0);
    CHECK(recorder.opacity == 255);
    g_records = 1;
    strip(1);
    round_(0);
    CHECK(!recorder.opacity);
    for (int i = 0; i < 6; i++) round_(0);
    CHECK(recorder.opacity == 255);                     /* Home hangs */
    wants("fpvos");
    strip(1);
    round_(0);
    CHECK(recorder.opacity == 255 && no_signs() && !tips.opacity);
    /* HDZero's own part hides the tips and gives them back. A 0 of its is never kept here */
    wants("open_ofdm");
    strip(1);
    round_(0);
    CHECK(tips.opacity == 255 && no_signs() && !recorder.opacity);
    tips.opacity = 0;
    round_(0);
    CHECK(!tips.opacity);
    tips.opacity = 255;
    round_(0);
    CHECK(tips.opacity == 255);
    g_records = 0;
    unlink(HELD);
    unlink(LINE);
    round_(0);
    CHECK(stock());
}

static void player(void) {
    unlink(RUN "radio/want");
    capsule_note = &connecting;
    capsule.visible = 1;
    put(LINE, PLAYER);
    round_(0);
    CHECK(stock());                                     /* it does not have the screen yet */
    put(HELD, "alpha=255\n");
    round_(0);
    CHECK(all_gone() && no_signs() && no_battery() && notes.opacity == 255);
    CHECK(!capsule.visible && !shown_note);             /* the two that were up already are gone, too */
    toast_note = &hot;
    DuNotificationViewToast_onEvent(&toast, &toast);
    CHECK(shown_note == &hot);
    capsule_note = &hot;
    DuNotificationViewCapsule_onEvent(&capsule, &capsule);
    CHECK(capsule.visible);
    capsule_note = &connecting;
    toast_note = &failed;
    DeviceMiscgGlassBattery.percent = 12;
    round_(0);
    CHECK(osd.opacity == 255 && oa.opacity == 255 && !no_battery() && no_signs());
    DeviceMiscgGlassBattery.percent = 99;
    round_(0);
    CHECK(all_gone());
    clean_look(&root, 1, g_now);
    CHECK(stock() && capsule.visible && shown_note == &failed);
    round_(0);
    CHECK(all_gone() && !capsule.visible && !shown_note);
    clean_look(&root, 0, g_now + CLEAN_FRESH_MS);       /* our own thread stands still */
    CHECK(stock() && capsule.visible && shown_note == &failed);
    round_(0);

    /* DJI takes its layer out while it is hidden, the player ends, and it is put back */
    view *const kept = root.views[0];
    root.views[0] = &oa_part;
    unlink(HELD);
    round_(0);
    CHECK(osd.opacity == 0);
    root.views[0] = kept;
    round_(0);
    CHECK(stock() && shown_note == &failed);
}

/* The player ends and a receiver begins at once: it hides DJI's signs while ours are still away, and gives back what was there */
static void one_after_the_other(void) {
    put(HELD, "alpha=255\n");
    put(LINE, PLAYER);
    round_(0);
    CHECK(all_gone());
    const int was[] = { rate.opacity, battery.opacity, card.opacity, mode.opacity };
    CHECK(was[0] == 255 && was[1] == 255 && was[2] == 255 && was[3] == 255);
    rate.opacity = battery.opacity = card.opacity = mode.opacity = 0;
    wants("open_ofdm");
    put(LINE, VIEWER);
    strip(1);
    round_(0);
    CHECK(osd.opacity == 255 && oa.opacity == 255 && no_signs() && !rate.opacity && !battery.opacity);
    unlink(HELD);
    round_(0);
    CHECK(!rate.opacity && !battery.opacity && !card.opacity && !mode.opacity);        /* not ours to give back */
    rate.opacity = was[0], battery.opacity = was[1], card.opacity = was[2], mode.opacity = was[3];
    CHECK(stock());
}

int main(void) {
    const tg_host host = { .mod_id = "home", .log = say };
    CHECK(clean_is_player(PLAYER) && clean_is_player("1 player keys=") && !clean_is_player(VIEWER) && !clean_is_player("") && !clean_is_player("1 player\n") && !clean_is_player("1 alpha=255\n2 player keys=1\n"));
    for (size_t i = 0; i < 4; i++) unlink((const char *const[]){ LINE, HELD, RUN "radio/want", RUN "radio/strip" }[i]);       /* of a run before */
    put(RADIO_BOOT_ID, "b1\n");
    clean_init(&host);
    CHECK(!g_logs);
    round_(0);
    CHECK(stock());
    receiver();
    recorders_sign();
    player();
    one_after_the_other();
    printf("clean picture: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
