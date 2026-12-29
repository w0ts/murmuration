/* What is read of a recording: the simulator's card, and the same files broken in every way. movie_test <folder with its files> <its OpenOFDM folder>
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "cells.h"
#include "movie.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

static movie of(const char *dir, const char *name) {
    char p[400];
    snprintf(p, sizeof p, "%s/%s", dir, name);
    return movie_read(p);
}

static movie of_bytes(const char *dir, const unsigned char *b, size_t n) {
    char p[400];
    snprintf(p, sizeof p, "%s/bytes", dir);
    FILE *f = fopen(p, "w");
    if (!f || fwrite(b, 1, n, f) != n || fclose(f)) { perror(p); exit(1); }
    return movie_read(p);
}

/* The simulator's lossless recordings: one file, and three that are one recording. Then the first one broken */
static void lossless(const char *dir) {
    char a[400], b[400];
    static const char *const NOT[] = { "OFDM_0001.mp4", "OFDM_.cells", "OFDM_0001_1.cells", "OFDM_0001_21.cells", "OFDM_0001_x.cells", "OFDM_0001_2.cells.new", "DJI_0001.cells", "" };
    CHECK(cells_part("OFDM_0001.cells") == 1 && cells_part("OFDM_0001_2.cells") == 2 && cells_part("OFDM_12345_20.cells") == 20);
    for (size_t i = 0; i < sizeof NOT / sizeof *NOT; i++) CHECK(!cells_part(NOT[i]));
    snprintf(a, sizeof a, "%s/OFDM_0001.cells", dir);
    movie m = cells_read(a, a);
    CHECK(m.is == MOVIE_GOOD && m.w == 960 && m.h == 720 && m.rate == 60 && m.ms == 1199 * 16667 / 1000 && !strcmp(m.codec, "lossless"));
    snprintf(a, sizeof a, "%s/OFDM_0002.cells", dir);
    snprintf(b, sizeof b, "%s/OFDM_0002_3.cells", dir);
    m = cells_read(a, b);
    CHECK(m.is == MOVIE_GOOD && m.ms == 1799 * 16667 / 1000);
    CHECK(cells_read(b, a).is != MOVIE_GOOD);                       /* the wrong way round */
    CHECK(cells_read("/nowhere", a).is != MOVIE_GOOD && cells_read(a, dir).is != MOVIE_GOOD);
    snprintf(b, sizeof b, "%s/cut", dir);                           /* the last picture is only half there: the one before it counts */
    FILE *in = fopen(a, "r"), *out = fopen(b, "w");
    static char part[172032 * 3 - 90000];
    if (!in || !out || fread(part, 1, sizeof part, in) != sizeof part || fwrite(part, 1, sizeof part, out) != sizeof part || fclose(out)) { perror(b); exit(1); }
    fclose(in);
    m = cells_read(b, b);
    CHECK(m.is == MOVIE_GOOD && m.ms == 16);
    if (truncate(b, 100) != 0) exit(1);
    CHECK(cells_read(b, b).is != MOVIE_GOOD);
    unlink(b);
}

/* The index alone, cut at every place and with every byte changed: never a crash, never a wrong "good" for a cut one */
static void breaks(const char *dir) {
    unsigned char b[2048];
    char p[400];
    snprintf(p, sizeof p, "%s/DJI_0103.MOV", dir);
    FILE *f = fopen(p, "r");
    if (!f || fseek(f, 16 + 16 + 34L * 5000000, SEEK_SET)) { perror(p); exit(1); }
    const size_t n = fread(b, 1, sizeof b, f);
    fclose(f);
    CHECK(of_bytes(dir, b, n).is == MOVIE_GOOD);
    int good = 0;
    for (size_t i = 0; i < n; i++) good += of_bytes(dir, b, i).is == MOVIE_GOOD;
    CHECK(good == 0);
    for (size_t i = 0; i < n; i++)
        for (int k = 0; k < 3; k++) {
            const unsigned char was = b[i];
            b[i] = (unsigned char[]){ 0, 0xff, (unsigned char)(was ^ 1) }[k];
            const movie m = of_bytes(dir, b, n);
            if (m.is == MOVIE_GOOD && (m.ms <= 0 || m.w <= 0 || m.w > MOVIE_MAX_W || m.h <= 0 || m.h > MOVIE_MAX_H)) good++;
            b[i] = was;
        }
    CHECK(good == 0);
}

int main(int argc, char **argv) {
    char s[64];
    if (argc < 3) return 2;
    lossless(argv[2]);
    movie m = of(argv[1], "DJI_0107.MOV");
    CHECK(m.is == MOVIE_GOOD && m.ms == 520000 && m.w == 1920 && m.h == 1080 && m.rate == 60 && !m.sound);
    movie_say(&m, s, sizeof s);
    CHECK(!strcmp(s, "1920 x 1080, 60 a second, H.264"));
    CHECK(!movie_why(&m)[0]);
    m = of(argv[1], "DJI_0098.MP4");
    CHECK(m.is == MOVIE_LARGE && !strcmp(m.codec, "H.265") && movie_why(&m)[0]);
    CHECK(of(argv[1], "DJI_0099.MOV").is == MOVIE_BROKEN);
    CHECK(of(argv[1], "none.MOV").is == MOVIE_BROKEN);
    breaks(argv[1]);
    movie_time(520000, s, sizeof s); CHECK(!strcmp(s, "8:40"));
    movie_time(3730000, s, sizeof s); CHECK(!strcmp(s, "1:02:10"));
    movie_time(-5, s, sizeof s); CHECK(!strcmp(s, "0:00"));
    for (int i = 3; i < argc; i++) {        /* real files: movie_test <folder> <OpenOFDM folder> <file>... */
        char time[16];
        m = movie_read(argv[i]);
        movie_say(&m, s, sizeof s);
        movie_time(m.ms, time, sizeof time);
        printf("%s: %d, %s, %s, sound %d\n", argv[i], m.is, time, s, m.sound);
    }
    printf("movie: %d checks, %d bad\n", g_n, g_bad);
    return g_bad != 0;
}
