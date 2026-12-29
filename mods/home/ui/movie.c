/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "movie.h"

#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "boxes.h"

static int64_t length_ms(int fd, part_of head) {        /* mdhd */
    uint8_t b[32];
    if (!box_get(fd, head, 0, b, 20)) return 0;
    const int wide = b[0] == 1;
    if (wide && !box_get(fd, head, 0, b, 32)) return 0;
    const int64_t scale = be32(b + (wide ? 20 : 12)), length = wide ? be64(b + 24) : (int64_t)be32(b + 16);
    return scale && length > 0 && length < INT64_MAX / 1000 ? length * 1000 / scale : 0;
}

static void name_codec(const char *four, char *out, size_t cap) {
    const int avc = !memcmp(four, "avc1", 4) || !memcmp(four, "avc3", 4), hevc = !memcmp(four, "hvc1", 4) || !memcmp(four, "hev1", 4);
    if (avc || hevc) { snprintf(out, cap, "%s", avc ? "H.264" : "H.265"); return; }
    for (int i = 0; i < 4; i++) out[i] = four[i] > ' ' && four[i] < 127 ? four[i] : '?';
    out[4] = 0;
}

static int read_video(int fd, part_of media, movie *m) {
    part_of head, info, table, desc, sizes;
    uint8_t b[44];
    if (!box_find(fd, media, "mdhd", 0, &head) || !box_find(fd, media, "minf", 0, &info) || !box_find(fd, info, "stbl", 0, &table) ||
        !box_find(fd, table, "stsd", 0, &desc) || !box_find(fd, table, "stsz", 0, &sizes) || !box_get(fd, desc, 0, b, sizeof b)) return 0;
    name_codec((const char *)b + 12, m->codec, sizeof m->codec);
    m->w = b[40] << 8 | b[41];
    m->h = b[42] << 8 | b[43];
    m->ms = length_ms(fd, head);
    if (!box_get(fd, sizes, 0, b, 12)) return 0;
    if (m->ms > 0) m->rate = (int)(((int64_t)be32(b + 8) * 1000 + m->ms / 2) / m->ms);
    return m->ms > 0 && m->w && m->h && be32(b + 8);
}

static int read_all(int fd, movie *m) {
    part_of file = { 0, lseek(fd, 0, SEEK_END) }, index, track, media, kind;
    int video = 0;
    if (!box_find(fd, file, "moov", 0, &index)) return 0;
    for (int i = 0; box_find(fd, index, "trak", i, &track); i++) {
        char b[12];
        if (!box_find(fd, track, "mdia", 0, &media) || !box_find(fd, media, "hdlr", 0, &kind) || !box_get(fd, kind, 0, b, sizeof b)) continue;
        if (!memcmp(b + 8, "soun", 4)) m->sound = 1;
        else if (!memcmp(b + 8, "vide", 4) && !video) video = read_video(fd, media, m);
    }
    return video;
}

movie movie_read(const char *path) {
    movie m = { .is = MOVIE_BROKEN };
    const int fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return m;
    if (read_all(fd, &m)) m.is = strncmp(m.codec, "H.26", 4) ? MOVIE_OTHER : m.w > MOVIE_MAX_W || m.h > MOVIE_MAX_H ? MOVIE_LARGE : MOVIE_GOOD;
    close(fd);
    return m;
}

const char *movie_why(const movie *m) {
    static const char *const W[] = { "", "", "It was cut off, or is not a video", "Its format cannot be played here", "Its picture is larger than the display" };
    return W[m->is];
}

void movie_time(int64_t ms, char *out, int cap) {
    const int s = (int)((ms < 0 ? 0 : ms) / 1000);
    if (s >= 3600) snprintf(out, (size_t)cap, "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60);
    else snprintf(out, (size_t)cap, "%d:%02d", s / 60, s % 60);
}

void movie_say(const movie *m, char *out, int cap) {
    if (m->is == MOVIE_UNKNOWN || m->is == MOVIE_BROKEN) snprintf(out, (size_t)cap, "%s", "Format unknown");
    else snprintf(out, (size_t)cap, "%d x %d, %d a second, %s", m->w, m->h, m->rate, m->codec);
}
