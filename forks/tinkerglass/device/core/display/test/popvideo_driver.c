/* Host driver for tg_popvideo.h: a real popup of lib/ui/ui.c, whose video memory is a file without a name here ($TG_UI_VIDEO), and
 * core.display's side, which popvideo.test.ts cuts out of display.c (POPUP_MAP). One case per run, argv[1].
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>
#include <dirent.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>

#include "../uisound.h"
#include "tg_life.h"
#include "ui_internal.h"
#include "tgc.h"

typedef struct { tg_popup_hdr *map; size_t len; int fd; dev_t dev; ino_t ino; const uint32_t *screen; } popmap;
static char g_pop[TGC_PATH_MAX], g_shown[TGC_PATH_MAX + 8];
static void popup_ack(int on) {
    if (!on) { unlink(g_shown); return; }
    const int fd = open(g_shown, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    assert(fd >= 0 && close(fd) == 0);
}

#include POPUP_MAP

static int g_server;
static popmap *round_(void) {
    assert(ui_sound_poll(g_server, NULL) == 0);
    return popup_map(g_pop);
}
static void end(popmap *pm) { munmap(pm->map, pm->len); close(pm->fd); free(pm); }

static tg_popup_hdr head(void) {
    tg_popup_hdr h;
    const int fd = open(g_pop, O_RDONLY);
    assert(fd >= 0 && pread(fd, &h, sizeof h, 0) == (ssize_t)sizeof h && close(fd) == 0);
    return h;
}
/* What the popup file takes of the memory, kB; and its sign of life, read as core.display does */
static long takes(tg_life *l) {
    struct stat st;
    const int fd = open(g_pop, O_RDONLY);
    assert(fd >= 0 && fstat(fd, &st) == 0 && st.st_size == (off_t)(tg_popup_life_at(TG_UI_W, TG_UI_H) + sizeof *l));
    assert(pread(fd, l, sizeof *l, (off_t)tg_popup_life_at(TG_UI_W, TG_UI_H)) == (ssize_t)sizeof *l && close(fd) == 0);
    return (long)st.st_blocks / 2;
}
static int descriptors(void) {
    int n = 0;
    DIR *d = opendir("/proc/self/fd");
    assert(d);
    while (readdir(d)) n++;
    closedir(d);
    return n;
}
static uint32_t at(const popmap *pm, int x, int y) { return tg_popup_pixels(pm->map)[(size_t)y * TG_UI_W + x]; }
static tg_ui *page(void) {
    tg_ui *ui = tg_ui_open_popup_at("page", 0, 0, TG_UI_W, TG_UI_H);
    assert(ui);
    tg_ui_hung_end(ui);
    tg_ui_rect(ui, 100, 50, 40, 40, 0, 0xff112233u);
    assert(tg_ui_present(ui) == 0);
    return ui;
}

static void in_video(void) {
    const int before = descriptors();
    tg_life l;
    tg_ui *ui = page();
    popmap *pm = round_();
    assert(pm && at(pm, 110, 60) == 0xff112233u && at(pm, 10, 10) == 0 && tg_popup_begin(pm->map) == 4);
    popup_ack(1);
    assert(head().magic == TG_POPUP_MAGIC_VIDEO && head().seq);
    printf("in video memory, the file takes %ld kB\n", takes(&l));
    assert(l.magic == TG_LIFE_MAGIC && l.pid == getpid() && l.how == TG_LIFE_END);
    assert(fcntl(tg_ui_popup_video(), F_GETFD) >= 0);
    /* shown for longer than an answer may take: it stays, and each frame arrives */
    for (uint32_t i = 1; i <= 6; i++) {
        usleep(300 * 1000);
        tg_ui_rect(ui, 100, 50, 40, 40, 0, 0xff000000u | i);
        assert(tg_ui_present(ui) == 0 && at(pm, 110, 60) == (0xff000000u | i));
    }
    assert(head().magic == TG_POPUP_MAGIC_VIDEO);
    /* the UI starts anew: it knows nothing any more, and is given all of it again */
    end(pm);
    tg_popvideo_drop(&g_popvideo);
    assert(!round_() && access(g_shown, F_OK) != 0);
    usleep(300 * 1000);
    tg_ui_present(ui);
    pm = round_();
    assert(pm && at(pm, 110, 60) == 0xff000006u);
    popup_ack(1);
    /* closed: what is mapped stays readable, and the memory goes with it */
    tg_ui_close(ui);
    assert(tg_ui_popup_video() == -1 && access(g_pop, F_OK) != 0 && at(pm, 110, 60) == 0xff000006u && pm->map->magic == TG_POPUP_MAGIC);
    end(pm);
    assert(ui_sound_poll(g_server, NULL) == 0);
    tg_popvideo_drop(&g_popvideo);
    assert(descriptors() == before);
    puts("back");
}

/* Drawing the first frame takes longer than an answer may: nothing is given up for it */
static void slow(void) {
    tg_ui *ui = tg_ui_open_popup_at("page", 0, 0, TG_UI_W, TG_UI_H);
    assert(ui);
    usleep((TG_POPVIDEO_ANSWER_MS + 500) * 1000);
    tg_ui_rect(ui, 100, 50, 40, 40, 0, 0xff112233u);
    assert(tg_ui_present(ui) == 0 && head().magic == TG_POPUP_MAGIC_VIDEO);
    popmap *pm = round_();
    assert(pm && at(pm, 110, 60) == 0xff112233u);
    end(pm);
    tg_ui_close(ui);
    puts("in video memory");
}

/* Nobody shows it, and there is no room for a file: the app hears it, and what it still draws ends nothing */
static void no_room(void) {
    static const uint64_t lines[TG_UI_LINES];
    tg_ui *ui = page();
    assert(head().magic == TG_POPUP_MAGIC_VIDEO);
    const struct rlimit none = { 4096, 4096 };
    signal(SIGXFSZ, SIG_IGN);
    assert(setrlimit(RLIMIT_FSIZE, &none) == 0);
    const int64_t from = tgc_mono_ms();
    while (access(g_pop, F_OK) == 0) {
        assert(tgc_mono_ms() - from < 6000 && ui_sound_poll(g_server, NULL) == 0);
        tg_ui_present(ui);
        usleep(20 * 1000);
    }
    (void)tg_ui_present_lines(ui, lines);
    assert(tg_ui_key(ui, 20) == TG_UI_EXIT);
    tg_ui_close(ui);
    puts("ended");
}

/* Nobody shows it */
static void unseen(int keys) {
    tg_life l;
    tg_ui *ui = page();
    popmap *old = round_();
    tg_popvideo_tidy(&g_popvideo, g_pop);
    assert(g_popvideo.fd >= 0);
    assert(old && head().magic == TG_POPUP_MAGIC_VIDEO);
    const int64_t from = tgc_mono_ms();
    while (head().magic == TG_POPUP_MAGIC_VIDEO) {
        assert(tgc_mono_ms() - from < 6000);
        if (keys) (void)tg_ui_key(ui, 20);
        else { usleep(20 * 1000); tg_ui_present(ui); }
        assert(ui_sound_poll(g_server, NULL) == 0);
    }
    const int64_t took = tgc_mono_ms() - from;
    assert(took >= 2700 && old->map->magic == 0 && tg_ui_popup_video() == -1);
    end(old);
    tg_popvideo_tidy(&g_popvideo, g_pop);
    assert(g_popvideo.fd == -1);                         /* the display keeps none of it */
    popmap *pm = round_();
    assert(pm && at(pm, 110, 60) == 0xff112233u);        /* nothing had to be drawn again */
    printf("not shown: a file, which takes %ld kB\n", takes(&l));
    assert(l.magic == TG_LIFE_MAGIC && l.how == TG_LIFE_END);
    tg_ui_rect(ui, 100, 50, 40, 40, 0, 0xff445566u);
    assert(tg_ui_present(ui) == 0 && at(pm, 110, 60) == 0xff445566u);
    end(pm);
    tg_ui_close(ui);
    ui = page();                                        /* it is not tried again */
    assert(head().magic == TG_POPUP_MAGIC);
    tg_ui_close(ui);
}

static void a_file(const char *why) {
    tg_life l;
    tg_ui *ui = page();
    assert(head().magic == TG_POPUP_MAGIC && tg_ui_popup_video() == -1);
    printf("%s: a file, which takes %ld kB\n", why, takes(&l));
    tg_ui_close(ui);
}

static void odd_things(void) {
    struct sockaddr_un a = { .sun_family = AF_UNIX };
    strcpy(a.sun_path, getenv("SOCKET"));
    const int before = descriptors(), s = socket(AF_UNIX, SOCK_DGRAM, 0), small = open("/dev/zero", O_RDONLY);
    struct stat st = { .st_dev = 1, .st_ino = 2 };
    /* the newest counts, and none is left open */
    for (int i = 0; i < 5; i++) assert(tg_popvideo_send(s, &a, small, &st));
    assert(ui_sound_poll(g_server, NULL) == 0 && g_popvideo.fd >= 0 && g_popvideo.ino == 2);
    const tg_popup_hdr h = { .magic = TG_POPUP_MAGIC_VIDEO, .w = TG_UI_W, .h = TG_UI_H };
    size_t len;
    assert(!tg_popvideo_map(g_popvideo.fd, &h, &len));  /* shorter than it should be: never mapped */
    tg_popvideo_drop(&g_popvideo);
    /* a word without a descriptor */
    const tg_popvideo_word w = { 'v', 1, 2 };
    assert(sendto(s, &w, sizeof w, 0, (struct sockaddr *)&a, sizeof a) == (ssize_t)sizeof w);
    assert(ui_sound_poll(g_server, NULL) == 0 && g_popvideo.fd == -1);
    close(small);
    close(s);
    assert(descriptors() == before);
    puts("refused");
}

int main(int argc, char **argv) {
    assert(argc == 2);
    tgc_join(g_pop, sizeof g_pop, TG_PATH_RUN, TG_FILE_POPUP);
    snprintf(g_shown, sizeof g_shown, "%s.shown", g_pop);
    char path[TGC_PATH_MAX];
    tgc_join(path, sizeof path, TG_PATH_RUN, TG_FILE_UI_SOUND_SOCKET);
    setenv("SOCKET", path, 1);
    if (!strcmp(argv[1], "nobody")) { a_file("nobody there"); return 0; }
    g_server = ui_sound_open(path);
    assert(g_server >= 0);
    if (!strcmp(argv[1], "video")) in_video();
    else if (!strcmp(argv[1], "unseen")) unseen(0);
    else if (!strcmp(argv[1], "unseen-waiting")) unseen(1);
    else if (!strcmp(argv[1], "slow")) slow();
    else if (!strcmp(argv[1], "no-room")) no_room();
    else if (!strcmp(argv[1], "odd")) odd_things();
    else a_file(argv[1]);
    return 0;
}
