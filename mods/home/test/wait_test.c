/* wait_test.c: DJI's side (preload/dji.c) in a made-up DJI UI: what run/radio/dji says after a loss, as time goes by. DJI_GONE_MS is 3 s here.
 * wait_test <root> [old|life|flash|nowhere]    old: DJI's UI has no function that asks the radio. life: the UI is a process of its own, which hangs, is slow,
 * is killed and starts again: how old its words are then (sdk/tg_dji.h). flash, nowhere: where they lie (preload/dji_keep.h). SPDX-License-Identifier: AGPL-3.0-or-later */
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include "tg.h"
#include "tg_dji.h"
#include "ask.h"
#include "dji_keep.h"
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

/* ---- life ---- */

static pid_t ui_starts(void) {
    static tg_host host;
    pthread_t t;
    const pid_t pid = fork();
    if (pid) return pid;
    host.log = (void *)quiet;
    fake_begin();
    if (tg_mod_init(&host) != 0 || pthread_create(&t, NULL, rounds, &host) != 0) _exit(2);
    for (;;) pause();
}

/* What a reader makes of it. NULL: that line is not there */
static void says(const char *when, const char *key, const char *want) {
    char text[512], v[16] = "";
    if (radio_read(RADIO_ROOT "/run/radio/dji", text, sizeof text) <= 0) text[0] = 0;
    (void)tg_dji_weigh(text, tg_dji_now_ms());
    const int there = radio_field(text, key, v, sizeof v), ok = want ? there && !strcmp(v, want) : !there;
    printf("  %s: %s=%s %s\n", when, key, there ? v : "(not said)", ok ? "ok" : "WRONG");
    g_bad += !ok;
}

static long long said_at(void) {
    char text[512], v[24];
    return radio_read(RADIO_ROOT "/run/radio/dji", text, sizeof text) > 0 && radio_field(text, "at", v, sizeof v) ? atoll(v) : -1;
}

static void that(const char *what, int ok) { printf("  %s %s\n", what, ok ? "ok" : "WRONG"); g_bad += !ok; }

/* When something was last written in a folder: each new word is a rename there */
static int64_t written(const char *dir) {
    struct stat st;
    return stat(dir, &st) == 0 ? (int64_t)st.st_mtim.tv_sec * 1000000000 + st.st_mtim.tv_nsec : -1;
}

static ino_t link_is(void) { struct stat st; return lstat(FILE_DJI, &st) == 0 && S_ISLNK(st.st_mode) ? st.st_ino : 0; }

/* run/ is on flash: the words go to memory, and every reader finds them by the link */
static int flash(void) {
    char to[300] = "", text[200];
    that("run is on flash here, and there is memory", dji_place() == DJI_IN_RAM);
    if (g_bad) return 1;
    (void)unlink(FILE_RAM);
    that("a word of an earlier start on flash", radio_text_store(FILE_DJI, "boot=earlier\nlinked=0\narmed=0\nlost=0\nat=1\n") == 0);
    pid_t ui = ui_starts();
    s(3);
    says("it runs", "linked", "0");
    that("it is a link", readlink(FILE_DJI, to, sizeof to - 1) > 0 && !strcmp(to, FILE_RAM));
    const long long first = said_at();
    const int64_t flash_was = written(DJI_DIR);
    const ino_t link_was = link_is();
    s(7);
    that("it is said again and again", said_at() - first >= 4000);
    that("and nothing is written on flash for it", written(DJI_DIR) == flash_was);
    kill(ui, SIGKILL);
    (void)waitpid(ui, NULL, 0);
    s(11);
    says("it was killed", "linked", NULL);
    /* power-off: memory is empty, the link is still there */
    (void)unlink(FILE_RAM);
    says("after power-off", "linked", NULL);
    ui = ui_starts();
    s(3);
    says("the next start", "linked", "0");
    that("on the link that was there", link_was && link_is() == link_was);
    kill(ui, SIGKILL);
    (void)waitpid(ui, NULL, 0);
    /* tgd was started again and run/ is in memory now: links are not taken along */
    (void)unlink(FILE_DJI);
    snprintf(text, sizeof text, "boot=this-start\npid=1\nlinked=0\narmed=0\nlost=2\nlosses=2\nat=%lld\n", (long long)tg_dji_now_ms());
    (void)radio_text_store(FILE_RAM, text);
    ui = ui_starts();
    s(1);
    says("the losses since power-on are not forgotten", "lost", "2");
    kill(ui, SIGKILL);
    (void)waitpid(ui, NULL, 0);
    /* there was no room for the link: the older file is still there */
    (void)unlink(FILE_DJI);
    (void)radio_text_store(FILE_DJI, "boot=this-start\npid=1\nlinked=0\narmed=0\nlost=0\nlosses=2\nat=1000\n");
    snprintf(text, sizeof text, "boot=this-start\npid=1\nlinked=0\narmed=0\nlost=3\nlosses=3\nat=%lld\n", (long long)tg_dji_now_ms());
    (void)radio_text_store(FILE_RAM, text);
    ui = ui_starts();
    s(1);
    says("the newer of two words counts", "lost", "3");
    kill(ui, SIGKILL);
    (void)waitpid(ui, NULL, 0);
    printf("flash: %d wrong\n", g_bad);
    return g_bad != 0;
}

/* No memory anywhere: written when something changes, and soon nobody believes it */
static int nowhere(void) {
    that("no memory here", dji_place() == DJI_ON_FLASH);
    if (g_bad) return 1;
    const pid_t ui = ui_starts();
    s(4);
    says("it runs", "linked", "0");
    const int64_t was = written(DJI_DIR);
    s(9);
    that("it is not written for the time", written(DJI_DIR) == was);
    says("and it is an old word", "linked", NULL);
    kill(ui, SIGKILL);
    (void)waitpid(ui, NULL, 0);
    printf("nowhere: %d wrong\n", g_bad);
    return g_bad != 0;
}

static int life(void) {
    (void)unlink(RADIO_ROOT "/run/radio/dji");
    (void)unlink(RADIO_ROOT "/run/radio/answered");
    pid_t ui = ui_starts();
    s(3);
    says("it runs", "linked", "0");
    const long long first = said_at();
    s(5);
    that("nothing changes, and it is said again and again", said_at() - first >= 3000 && tg_dji_now_ms() - said_at() < 3000);
    double up = 0;                  /* the services read the time there */
    FILE *f = fopen("/proc/uptime", "r");
    if (f) { if (fscanf(f, "%lf", &up) != 1) up = 0; fclose(f); }
    that("the clock is the one of /proc/uptime (an LXC container makes up its own)", up > 0 && up * 1000 - said_at() < 3000 && said_at() - up * 1000 < 100);
    kill(ui, SIGSTOP);
    s(5);
    says("slow for 5 s", "linked", "0");
    s(6.5);
    says("it hangs, and its process is there", "linked", NULL);
    says("it hangs, and its process is there", "lost", NULL);
    that("the process is there", kill(ui, 0) == 0);
    kill(ui, SIGCONT);
    s(3);
    says("it goes on", "linked", "0");
    kill(ui, SIGKILL);
    (void)waitpid(ui, NULL, 0);
    s(11);
    says("it was killed", "linked", NULL);
    ui = ui_starts();
    s(3);
    says("it was started again", "linked", "0");
    /* nothing can be written: a full storage. The words stay, and nobody believes them */
    if (geteuid() == 0) puts("  root may write everywhere: a full storage is not tried");
    else {
        const long long before = said_at();
        (void)chmod(RADIO_ROOT "/run/radio", 0500);
        s(11);
        that("nothing was written", said_at() == before);
        says("nothing can be written", "linked", NULL);
        (void)chmod(RADIO_ROOT "/run/radio", 0700);
        s(3);
        says("there is room again", "linked", "0");
    }
    kill(ui, SIGKILL);
    (void)waitpid(ui, NULL, 0);
    printf("life: %d wrong\n", g_bad);
    return g_bad != 0;
}

int main(int argc, char **argv) {
    static tg_host host;
    pthread_t t;
    if (argc > 2 && !strcmp(argv[2], "life")) return life();
    if (argc > 2 && !strcmp(argv[2], "flash")) return flash();
    if (argc > 2 && !strcmp(argv[2], "nowhere")) return nowhere();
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
