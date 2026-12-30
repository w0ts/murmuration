/* The simulator's player: no picture, only a clock (ui/player.h). Also stands for HDZero's program: "play --home <file> <ms> [<percent>]",
 * and "convert", which makes no video either (rust/home/src/making.rs).
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <sys/file.h>
#include <unistd.h>

#include "cells.h"
#include "movie.h"

enum { STEP_MS = 50 };

static void note(const char *what) {        /* for the tests */
    const char *path = getenv("PLAYER_LOG");
    FILE *f = path ? fopen(path, "a") : NULL;
    if (!f) return;
    fputs(what, f);
    fclose(f);
}

/* The screen, as the real one holds it: Home must not take this for another program's picture */
static void hold(void) {
    char path[400];
    snprintf(path, sizeof path, "%s/data/tinkerglass/run/display/gui_hide", getenv("TG_ROOT") ? getenv("TG_ROOT") : ".");
    const int fd = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0 || flock(fd, LOCK_EX | LOCK_NB) != 0) note("no screen\n");
}

static volatile sig_atomic_t g_stop;
static void stop(int s) { (void)s; g_stop = 1; }

static void convert_says(const char *state, int percent, const char *file) {
    char path[400], tmp[410];
    snprintf(path, sizeof path, "%s/convert.state", getenv("TG_RUN_DIR"));
    snprintf(tmp, sizeof tmp, "%s.new", path);
    FILE *f = fopen(tmp, "w");
    if (!f) return;
    fprintf(f, "state=%s\npercent=%d\nleft=%d\nkind=H.264\nfile=%s\nwhy=%s\n", state, percent, (100 - percent) * 2, file, strcmp(state, "failed") ? "" : "no encoder");
    if (fclose(f) == 0) rename(tmp, path);
}

/* convert --file <name> --dir <folder> --backend h264 */
static int convert(char **argv) {
    char line[400], path[400], made[64];
    snprintf(line, sizeof line, "convert %s %s%s%s part=%s\n", argv[3], argv[7], argv[8] ? " " : "", argv[8] ? argv[8] : "", getenv("TG_MOD_ID"));
    note(line);
    snprintf(made, sizeof made, "%.*s.mp4", (int)strcspn(argv[3], "."), argv[3]);
    signal(SIGTERM, stop);
    for (int i = 0; i <= 10; i++) {
        if (g_stop) { note("convert stopped\n"); convert_says("stopped", i * 10, made); return 1; }
        if (getenv("MAKING_FAILS")) { convert_says("failed", 0, made); return 1; }
        convert_says("run", i * 10, made);
        usleep(getenv("MAKING_SLOW") ? 700000 : 300000);
    }
    snprintf(path, sizeof path, "%s/%s", argv[5], made);
    FILE *f = fopen(path, "w");
    if (!f || fputs("a video", f) < 0 || fclose(f)) return 1;
    convert_says("done", 100, made);
    return 0;
}

/* All files of a lossless one, as HDZero's own player finds them */
static movie lossless(const char *first) {
    char last[400], next[420];
    snprintf(last, sizeof last, "%s", first);
    for (int i = 2; i <= CELLS_PARTS; i++) {
        snprintf(next, sizeof next, "%.*s_%d.cells", (int)(strlen(first) - 6), first, i);
        if (access(next, R_OK) != 0) break;
        snprintf(last, sizeof last, "%.399s", next);
    }
    return cells_read(first, last);
}

/* --picture <recording> <picture>: stripes, another colour for each recording (rust/player/src/preview.rs) */
static int picture(const char *video, const char *to) {
    enum { W = 328, H = 184 };
    if (getenv("PICTURES_NEVER")) return 2;
    const int good = movie_read(video).is == MOVIE_GOOD;
    unsigned hue = 0;
    for (const char *p = video; *p; p++) hue = hue * 31 + (unsigned char)*p;
    FILE *f = fopen(to, "wb");
    if (!f) return 3;
    const unsigned char head[8] = { 'T', 'G', 'P', '1', good ? W & 255 : 0, good ? W >> 8 : 0, good ? H : 0, 0 };
    fwrite(head, 1, sizeof head, f);
    for (int i = 0; good && i < W * H; i++) {
        const unsigned c = ((i % W + i / W) / 12 % 2 ? 0x4208u : 0u) + (hue & 0xbdf7u) / 2;
        fputc((int)(c & 255), f);
        fputc((int)(c >> 8 & 255), f);
    }
    return fclose(f) ? 3 : good ? 0 : 1;
}

int main(int argc, char **argv) {
    char line[400];
    if (argc == 4 && !strcmp(argv[1], "--picture")) return picture(argv[2], argv[3]);
    if ((argc == 8 || (argc == 9 && !strcmp(argv[8], "--no-osd"))) && !strcmp(argv[1], "convert")) return convert(argv);
    const int hdzero = (argc == 5 || argc == 6) && !strcmp(argv[1], "play") && !strcmp(argv[2], "--home");
    if (hdzero) { note("HDZero's "); argv += 2; argc -= 2; }
    if (argc < 3) return 2;
    const movie m = hdzero ? lossless(argv[1]) : movie_read(argv[1]);
    long long at = atoll(argv[2]);
    int goes = 1, percent = argc > 3 ? atoi(argv[3]) : 100;
    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stdin, NULL, _IONBF, 0);
    const char *slash = strrchr(argv[1], '/');
    snprintf(line, sizeof line, "open %s %s%s%s\n", slash ? slash + 1 : argv[1], argv[2], argc > 3 ? " " : "", argc > 3 ? argv[3] : "");
    note(line);
    if (m.is != MOVIE_GOOD) { printf("why %s\n", movie_why(&m)); return 1; }
    if (getenv("PLAYER_DIES")) return 1;
    hold();
    for (;;) {
        struct pollfd p = { .fd = 0, .events = POLLIN };
        if (poll(&p, 1, STEP_MS) > 0) {
            if (!fgets(line, sizeof line, stdin)) { note("closed\n"); return 0; }
            note(line);
            if (!strncmp(line, "pause", 5)) goes = 0;
            else if (!strncmp(line, "go", 2)) goes = 1;
            else if (!strncmp(line, "seek ", 5)) at = atoll(line + 5);
            else if (!strncmp(line, "speed ", 6)) percent = atoi(line + 6);
        } else if (goes) at += STEP_MS * percent / 100;
        if (at > m.ms) at = m.ms;
        if (at < 0) at = 0;
        printf("at %lld %s\n", at, percent < 0 && at == 0 ? "start" : percent > 0 && at >= m.ms ? "end" : goes ? "go" : "pause");
    }
}
