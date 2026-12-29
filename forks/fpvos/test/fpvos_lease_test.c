/*
 * fpvos_lease_test.c — DJI's UI over the picture or hidden (video_out.c), with a stand-in for core.display that reads the
 * lease as display.c does and notes every alpha it finds.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "../service/video_out.c"
#undef NDEBUG
#include <assert.h>

static char g_hide[200], g_hidden[200];
static atomic_int g_end, g_hid, g_over, g_back;

static void *display(void *arg) {
    (void)arg;
    while (!atomic_load(&g_end)) {
        char b[160] = "";
        const int fd = open(g_hide, O_RDONLY | O_CLOEXEC);
        const int held = fd >= 0 && flock(fd, LOCK_SH | LOCK_NB) != 0;
        if (held && pread(fd, b, sizeof b - 1, 0) > 0) { /* (none yet: between the lock and the line, some microseconds) */
            const char *a = strstr(b, "alpha=");
            assert(a);
            /* the home screen's bars, when it is installed; the line is as long as before at every alpha */
            assert(!!strstr(b, " keys=108,103,105") == !!radio_managed() && b[strlen(b) - 1] == '\n');
            static size_t len;
            assert(!len || len == strlen(b));
            len = strlen(b);
            atomic_store(&g_back, strstr(b, radio_managed() ? "105,158 " : " keys=158 ") != NULL);
            atomic_fetch_add(atoi(a + 6) ? &g_over : &g_hid, 1);
            const int ack = open(g_hidden, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
            assert(ack >= 0);
            close(ack);
        } else if (!held) {
            (void)unlink(g_hidden);
        }
        if (fd >= 0) close(fd);
        usleep(2000);
    }
    return NULL;
}

static void seen(int hid, int over) {
    atomic_store(&g_hid, 0);
    atomic_store(&g_over, 0);
    usleep(50000);
    assert(!!atomic_load(&g_hid) == hid && !!atomic_load(&g_over) == over);
}

int main(void) {
    char root[] = "/tmp/fpvos_lease_XXXXXX", cmd[300];
    assert(mkdtemp(root) && setenv("TG_RUN_ROOT", root, 1) == 0);
    snprintf(g_hide, sizeof g_hide, "%s/" TG_FILE_GUI_HIDE, root);
    snprintf(g_hidden, sizeof g_hidden, "%s/" TG_FILE_GUI_HIDDEN, root);
    snprintf(cmd, sizeof cmd, "mkdir -p '%s/display'", root);
    assert(system(cmd) == 0);
    pthread_t t;
    assert(pthread_create(&t, NULL, display, NULL) == 0);

    fpvos_video_out v = { .hide_fd = gui_hide_begin(0, 0) }; /* as ever: hidden, then shown */
    assert(v.hide_fd >= 0 && atomic_load(&g_hid) && !atomic_load(&g_over));
    fpvos_video_show_ui(&v, 1);
    usleep(20000);
    seen(0, 1);
    fpvos_video_show_ui(&v, 0);
    usleep(20000);
    seen(1, 0);
    gui_hide_end(v.hide_fd);
    assert(access(g_hide, F_OK) != 0);

    atomic_store(&g_hid, 0);
    atomic_store(&g_over, 0);
    v = (fpvos_video_out){ .hide_fd = gui_hide_begin(255, 0), .ui_shown = 1 }; /* under a home screen: never hidden */
    fpvos_video_show_ui(&v, 1);
    usleep(20000);
    assert(v.hide_fd >= 0 && !atomic_load(&g_hid) && atomic_load(&g_over));
    assert(!atomic_load(&g_back));
    away_set(&v, 1);                /* DJI's camera view: Back is ours, at every alpha */
    usleep(20000);
    assert(atomic_load(&g_back));
    fpvos_video_show_ui(&v, 0);
    usleep(20000);
    assert(atomic_load(&g_back) && v.away);
    away_set(&v, 0);
    usleep(20000);
    assert(!atomic_load(&g_back));
    gui_hide_end(v.hide_fd);

    atomic_store(&g_end, 1);
    pthread_join(t, NULL);
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", root);
    assert(system(cmd) == 0);
    printf("fpvos_lease_test: OK\n");
    return 0;
}
