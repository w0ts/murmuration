/*
 * fpvos_last_test.c: `channels --last`, the row in Select Aircraft, while a session runs, while there is only a look for the air unit, and with
 * nothing there; with the plugin in the version's folder, only in the modules' folder, and nowhere. The lock is held by a process of its own, as in use; the program it would start says so in place of it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#define main channels_main
#include "../channels.c"
#undef main

#include "fpvos_paths.h"
#include <assert.h>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/wait.h>
#include <time.h>

/* no list in here */
tg_ui *tg_ui_open_popup(const char *name) { (void)name; return NULL; }
void tg_ui_close(tg_ui *ui) { (void)ui; }
int tg_ui_key(tg_ui *ui, int timeout_ms) { (void)ui; (void)timeout_ms; return TG_UI_EXIT; }
void tg_ui_key_sounds(tg_ui *ui) { (void)ui; }
int tg_ui_load_palette(tg_ui *ui) { (void)ui; return 0; }
int tg_ui_dialog(tg_ui *ui, const char *title, const char *text, const char *yes, const char *no, int sel) { (void)ui; (void)title; (void)text; (void)yes; (void)no; (void)sel; return 0; }
void tg_ui_message(tg_ui *ui, const char *title, const char *text) { (void)ui; (void)title; (void)text; }
int tg_ui_move(const tg_ui_item *items, int n, int sel, int dir) { (void)items; (void)n; (void)dir; return sel; }
void tg_ui_pane(tg_ui *ui, const tg_ui_screen *s) { (void)ui; (void)s; }
int tg_ui_present(tg_ui *ui) { (void)ui; return 0; }
static char g_dir[] = "/tmp/fpvos_last_XXXXXX";

/* Holds the lock with `says` in it, until told to leave, `ms` later */
static pid_t holds(const char *lock, const char *leave, const char *says, int ms) {
    int up[2];
    char b;
    assert(pipe(up) == 0);
    const pid_t pid = fork();
    assert(pid >= 0);
    if (pid == 0) {
        const int fd = open(lock, O_RDWR | O_CREAT | O_TRUNC, 0644);
        if (fd < 0 || flock(fd, LOCK_EX) != 0 || write(fd, says, strlen(says)) != (ssize_t)strlen(says) || write(up[1], "u", 1u) != 1) _exit(1);
        for (int t = 0; t < 1000 && access(leave, F_OK) != 0; t++) usleep(10000);
        usleep((useconds_t)ms * 1000u);
        _exit(0);
    }
    assert(read(up[0], &b, 1u) == 1 && close(up[0]) == 0 && close(up[1]) == 0);
    return pid;
}

/* `channels --last`: 1: it started a session, and nobody had the radio then */
static int last(const char *started) {
    int st;
    (void)unlink(started);
    const pid_t pid = fork();
    assert(pid >= 0);
    if (pid == 0) {
        char *argv[] = { (char *)"channels", (char *)"--last", NULL };
        _exit(channels_main(2, argv));
    }
    assert(waitpid(pid, &st, 0) == pid && WIFEXITED(st) && WEXITSTATUS(st) == 0);
    return access(started, F_OK) == 0;
}

/* Plugins on /data, as in one package: the version's folder has none of ours. And with it nowhere it says why */
static void only_in_modules(const char *bin, const char *started) {
    char text[900], why[320];
    snprintf(text, sizeof text, "r=%s" TG_PATH_RUN " m=%s" TGC_PATH_MODULES "/fpvos/v1-ab && mkdir -p \"$r\" \"$m/bin\" && mv %s \"$m/bin/fpvos_view\" && "
             "rm -rf %s/mods && echo 'module fpvos v1-ab runs' > \"$r/modules\"", g_dir, g_dir, bin, g_dir);
    assert(system(text) == 0 && setenv("TG_ROOT", g_dir, 1) == 0);
    assert(last(started));
    snprintf(why, sizeof why, "%s/" TG_HOME_STATUS, g_dir);
    assert(access(why, F_OK) != 0);

    snprintf(text, sizeof text, "rm -rf %s" TGC_PATH_MODULES, g_dir);
    assert(system(text) == 0);
    (void)unlink(started);
    int st;
    const pid_t pid = fork();
    assert(pid >= 0);
    if (pid == 0) {
        char *argv[] = { (char *)"channels", (char *)"--last", NULL };
        _exit(channels_main(2, argv));
    }
    assert(waitpid(pid, &st, 0) == pid && WIFEXITED(st) && WEXITSTATUS(st) == 127 && access(started, F_OK) != 0);
    static struct stat was;
    tg_status s;
    assert(tg_status_load(why, &was, &s) >= 0 && s.tone == TG_TONE_RED && !strcmp(s.detail, "Plugin fpvOS incomplete"));
}

int main(void) {
    char mod[200], bin[300], lock[200], leave[200], started[200], text[700];
    assert(mkdtemp(g_dir));
    snprintf(mod, sizeof mod, "mkdir -p %s/mods/fpvos/assets %s/bin", g_dir, g_dir);
    assert(system(mod) == 0);
    assert(setenv("TG_CURRENT_DIR", g_dir, 1) == 0 && setenv("TG_RUN_DIR", g_dir, 1) == 0 && setenv("TG_DATA_DIR", g_dir, 1) == 0);
    snprintf(mod, sizeof mod, "%s/mods/fpvos", g_dir);
    (void)fpvos_view_bin(bin, sizeof bin, mod);
    snprintf(lock, sizeof lock, "%s/" TG_FPVOS_LOCK_FILE, g_dir);
    snprintf(leave, sizeof leave, "%s/" TG_FPVOS_LEAVE_FILE, g_dir);
    snprintf(started, sizeof started, "%s/started", g_dir);
    snprintf(text, sizeof text, "mkdir -p \"$(dirname %s)\"", bin);
    assert(system(text) == 0);
    /* it says that it was started only if the lock is free */
    snprintf(text, sizeof text, "#!/bin/sh\n[ \"$1\" = session ] && flock -n %s touch %s\n", lock, started);
    FILE *f = fopen(bin, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0 && chmod(bin, 0755) == 0);

    int st;
    assert(last(started)); /* nothing there */
    pid_t pid = holds(lock, leave, "", 0);
    assert(!last(started) && access(leave, F_OK) != 0); /* a session: it stays */
    assert(kill(pid, SIGKILL) == 0 && waitpid(pid, &st, 0) == pid);
    pid = holds(lock, leave, FPVOS_LOCK_LOOKS, 300);
    assert(last(started)); /* a look: ended first */
    assert(waitpid(pid, &st, 0) == pid && WIFEXITED(st) && WEXITSTATUS(st) == 0);

#ifdef GOGGLES3
    only_in_modules(bin, started);
#endif
    snprintf(text, sizeof text, "rm -rf '%s'", g_dir);
    assert(system(text) == 0);
    printf("fpvos_last_test: ok\n");
    return 0;
}
