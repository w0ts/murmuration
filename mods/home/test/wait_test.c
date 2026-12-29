/* wait_test.c: DJI's side (preload/dji.c) in a made-up DJI UI: what run/radio/dji says after a loss, as time goes by. DJI_GONE_MS is 3 s here.
 * wait_test <root> [old]    old: DJI's UI has no function that asks the radio. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "tg.h"
#include "ask.h"
#include "dji_ours_in.h"
#include "radio_obey.h"
#include "background.h"
#include "give.h"
#include "osd_fonts.h"
#include "recorder_in.h"
#include "sound.h"

extern int fake_radio, fake_there, fake_row;
void fake_begin(void);
int CoreRoot__DoesNeedUpdate(void *root);
int tg_mod_init(const tg_host *host);

void sound_init(const tg_host *h) { (void)h; }
void sound_changed(void) {}
void sound_started(void) {}
void background_init(const tg_host *h) { (void)h; }
void background_changed(void) {}
void osd_fonts_init(const tg_host *h) { (void)h; }
void osd_fonts_changed(void) {}
void recorder_init(const tg_host *h) { (void)h; }
int given_write(const char *path, const char *boot) { (void)path; (void)boot; return 0; }

/* the other parts of DJI's side, not asked here */
void dji_ours_step(const char *boot, int64_t now) { (void)boot; (void)now; }
void dji_camera_step(const char *boot, int armed, int64_t now) { (void)boot; (void)armed; (void)now; }
void dji_link_step(const char *boot, int armed, int64_t now) { (void)boot; (void)armed; (void)now; }
void clean_step(int64_t now) { (void)now; }
void ask_step(int64_t now) { (void)now; }
void dji_ours_look(void *root, int linked, int type, int64_t now) { (void)root; (void)linked; (void)type; (void)now; }
void dji_camera_look(int linked, int64_t now) { (void)linked; (void)now; }
void dji_link_look(int linked, int type, int64_t now) { (void)linked; (void)type; (void)now; }
void clean_look(void *root, int linked, int64_t now) { (void)root; (void)linked; (void)now; }
void dji_ours_changed(void) {}
void dji_camera_changed(void) {}
void dji_link_changed(void) {}
void ask_init(const tg_host *host) { (void)host; }
void dji_ours_init(const tg_host *host) { (void)host; }
void dji_camera_init(const tg_host *host) { (void)host; }
void dji_link_init(const tg_host *host) { (void)host; }
void clean_init(const tg_host *host) { (void)host; }

static void quiet(int level, const char *tag, const char *fmt, ...) { (void)level; (void)tag; (void)fmt; }
static int g_bad;

static void *rounds(void *arg) { for (;; usleep(20000)) CoreRoot__DoesNeedUpdate(arg); return NULL; }

static void is(const char *when, const char *key, int want) {
    char text[512], v[16] = "none";
    (void)(radio_read(RADIO_ROOT "/run/radio/dji", text, sizeof text) > 0 && radio_field(text, key, v, sizeof v));
    const int ok = atoi(v) == want && strcmp(v, "none");
    printf("  %s: %s=%s %s\n", when, key, v, ok ? "ok" : "WRONG");
    g_bad += !ok;
}
/* DJI's radio itself said twice that nobody is linked */
static void heard(const char *when, int want) {
    char text[512], v[16] = "";
    if (radio_read(RADIO_ROOT "/run/radio/dji", text, sizeof text) <= 0 || !radio_field(text, "heard", v, sizeof v)) v[0] = 0;
    const int ok = !strcmp(v, want ? "1" : "");
    printf("  %s: heard=%s %s\n", when, v, ok ? "ok" : "WRONG");
    g_bad += !ok;
}
static void s(double seconds) { usleep((useconds_t)(seconds * 1e6)); }
static void flight(int row) { fake_row = row; s(0.6); fake_there = 1; s(2); fake_there = 0; s(1.2); }

int main(int argc, char **argv) {
    static tg_host host;
    pthread_t t;
    (void)argv;
    host.log = (void *)quiet;
    fake_begin();
    if (tg_mod_init(&host) != 0 || pthread_create(&t, NULL, rounds, &host) != 0) return 2;
    s(0.3);
    heard("one answer", 0);
    s(0.9);
    is("nobody was there", "lost", 0);
    heard("two answers", argc <= 2);
    fake_radio = 0;
    s(0.9);
    heard("the radio does not answer", 0);
    fake_radio = 1;
    s(1.2);
    flight(0);
    is("an air unit is gone", "lost", 1);
    is("an air unit is gone", "unit", 1);
    s(4);
    if (argc > 2) { is("nobody knows whether the radio answers", "lost", 1); return g_bad != 0; }
    is("3 s later", "lost", 0);
    is("3 s later", "losses", 1);
    heard("3 s later", 1);
    flight(0);
    fake_radio = 0;
    s(6);
    is("the radio does not answer", "lost", 2);
    fake_radio = 1;
    s(1.5);
    is("it answers again", "lost", 2);
    s(3);
    is("3 s later", "lost", 0);
    flight(1);
    s(6);
    is("a drone of DJI's", "lost", 3);
    flight(0);
    s(6);
    is("an air unit after it", "lost", 4);
    is("an air unit after it", "owes", 3);
    char boot[64], text[128];
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    snprintf(text, sizeof text, "boot=%s\nlost=4\n", boot);
    if (radio_text_store(RADIO_ROOT "/run/radio/answered", text) != 0) return 2;
    s(1);
    is("answered", "owes", 0);
    fake_row = 0; s(0.6); fake_there = 1; s(1.5); heard("an aircraft", 0); fake_radio = 0; s(1); fake_there = 0;
    s(5);
    is("a radio that is silent says connected for ever", "linked", 1);
    printf("wait: %d wrong\n", g_bad);
    return g_bad != 0;
}
