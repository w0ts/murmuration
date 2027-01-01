/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* How often main.c loads our part into DJI's media server: once per process and version, whatever changes in the settings.
 * The injector is made up; the "media server" is this very process.   load_test <empty folder> */
#include <assert.h>

#define main program
#include "../main.c"
#undef main

static int loads, answer;               /* inject_call()'s own result */
static long part;                       /* rvw_display_arm()'s */
static bool mapped;
static pid_t media;

pid_t inject_find(const char *comm) { return !strcmp(comm, MEDIA) ? media : 0; }
int inject_alive(pid_t pid, const char *comm) { return pid && pid == inject_find(comm); }
int inject_maps_has(pid_t pid, const char *s) { (void)pid; (void)s; return mapped; }
void inject_set_cancel(volatile sig_atomic_t *f) { (void)f; }
#ifdef BEFORE                           /* the injector as it was: the test is red */
int inject_call(pid_t pid, const char *lib, const char *sym, const char *arg, int ms, long *ret, char *err, size_t n) {
#else
int inject_call(pid_t pid, const struct inject_rest *rest, const char *lib, const char *sym, const char *arg, int ms, long *ret, char *err, size_t n) {
    assert(!strcmp(rest->file, "/system/bin/dji_media_server") && rest->back_at);
#endif
    (void)ms;
    assert(pid == media && !strcmp(lib, g_lib) && !strcmp(sym, "rvw_display_arm") && !strcmp(arg, g_disp_conf));
    snprintf(err, n, answer ? "made up" : "");
    if (answer != -3) loads++, mapped = true;
    if (answer == -1) media = 0;        /* it ended by itself */
    *ret = part;
    return answer;
}
int plane_crop_off(int (*may)(void), char *why, size_t n) { (void)may; (void)why; (void)n; return 0; }

static void library(const char *bytes) { assert(write_file(g_lib, bytes) == 0); }
/* A new instance of the program, as after every change of a setting */
static int again(bool soft) {
    g_media = g_disp_failed = 0;
    g_disp_tries = 0;
    g_soft = soft;
    assert(set_display(0) == 0);
    return arm_display();
}

int main(int argc, char **argv) {
    assert(argc == 2);
    snprintf(g_run, sizeof g_run, "%s", argv[1]);
    snprintf(g_log, sizeof g_log, "%s/log", argv[1]);
    snprintf(g_lib, sizeof g_lib, "%s/realview_wide.so", argv[1]);
    snprintf(g_disp_conf, sizeof g_disp_conf, "%s/display.conf", argv[1]);
    snprintf(g_boot, sizeof g_boot, "boot-1");
#ifndef BEFORE
    snprintf(g_armed, sizeof g_armed, "%s/armed", argv[1]);
#endif
    media = getpid();
    library("version 1");

    /* mapped, but it said no: that is no loading that counts */
    part = -3;
    assert(again(true) < 0 && loads == 1);
    part = 0;
    assert(again(true) == 0 && loads == 2 && g_media == media);

    /* off, on, off, on: the file only */
    for (int i = 0; i < 4; i++) assert(again(i & 1) == 0 && g_media == media);
    assert(loads == 2);
    char conf[1500];
    assert(radio_read(g_disp_conf, conf, sizeof conf) > 0 && strstr(conf, "room = "));

#ifndef BEFORE
    /* the same version, unpacked anew: still not */
    unlink(g_lib);
    library("version 1");
    assert(again(true) == 0 && loads == 2);
    /* another one: loaded, once */
    library("version 2");
    assert(again(true) == 0 && loads == 3 && again(true) == 0 && loads == 3);

    /* DJI's service has started anew: another process, or the same number later, or another boot */
    pid_t child = fork();
    if (!child) for (;;) pause();
    media = child;
    mapped = false;
    assert(again(true) == 0 && loads == 4 && again(true) == 0 && loads == 4);
    snprintf(g_boot, sizeof g_boot, "boot-2");
    assert(again(true) == 0 && loads == 5);
    mapped = false;                     /* the word alone is not enough, either */
    assert(again(true) == 0 && loads == 6);
    kill(child, SIGKILL);

    /* the main thread is busy: nothing was loaded, no try is lost, and it is given up in the end */
    media = getpid();
    answer = -3;
    unlink(g_armed);
    again(true);
    for (int i = 1; i < NO_REST_MAX - 1; i++) assert(arm_display() < 0 && !display_given_up(media));
    assert(arm_display() < 0 && display_given_up(media) && loads == 6 && !g_broken);
    /* it ends by itself while our part goes in: the next one gets it, but not one after the other for ever */
    g_disp_failed = 0;
    answer = -1;
    assert(!g_died && arm_display() < 0 && g_died && !g_broken && !dies_of_it(0));
    media = getpid();
    answer = 0;
    assert(!display_given_up(media) && arm_display() == 0 && g_media == media);
    assert(!dies_of_it(60000) && dies_of_it(0));
    g_media = 0;
    unlink(g_armed);
    /* cut short in our call: DJI's service is started anew, not tried again */
    g_disp_failed = 0;
    answer = -2;
    assert(arm_display() < 0 && g_broken == media && display_given_up(media));
#endif
    puts("load_test: ok");
    return 0;
}
