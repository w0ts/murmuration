/* mov.c: a MOV or MP4 as a source: H.264 or H.265, 8 bit, 4:2:0. The sound is left out.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "movie.h"
#include "source.h"
#include "sps.h"
#include "track.h"

enum { ENTRY_HEAD = 8 + 86 /* stsd: before the first entry's own boxes */, CONFIG_MAX = 4096, SETS_MAX = CONFIG_MAX + 512 };
enum { CODED_MAX_W = 1920 + 128, CODED_MAX_H = 1080 + 72, SHOWN_MAX_H = 1080 };       /* the largest blocks have 64 pixels, and some store one more */
enum { VPS = 32, PPS = 34 };        /* H.265; the other sets there are only words */

typedef struct {
    int fd, length_bytes;           /* of the length before each part of a picture */
    int codec;
    sps size;                       /* as the video says first; w 0: it has not yet */
    const char *odd;                /* it cannot be played because of its size */
    track t;
    place at;
    int more;                       /* `at` is a picture; -1: broken */
    int64_t lead;                   /* after a jump: pictures shown before the key picture need ones from before it */
    size_t sets_n;
    uint8_t sets[SETS_MAX];
} mov;

static const uint8_t START[4] = { 0, 0, 0, 1 };

/* The video says how large its pictures are, at its start and wherever it wants: that counts, and not the index, which may say
 * the size with or without what is cut off, or another. 0: it cannot be played, or becomes another size on its way: the decoder
 * would write past the pictures' memory */
static int fits(mov *m, const uint8_t *part, size_t n) {
    sps s;
    if (!sps_is(m->codec, part, n)) return 1;
    if (!sps_read(m->codec, part, n, &s)) m->odd = "Its format cannot be played here";
    else if (m->size.w) m->odd = s.coded_w == m->size.coded_w && s.coded_h == m->size.coded_h ? NULL : "Its picture changes its size";
    else if (s.w > MOVIE_MAX_W || s.h > MOVIE_MAX_H || s.coded_w > CODED_MAX_W || s.coded_h > CODED_MAX_H) m->odd = "Its picture is larger than the display";
    else m->size = s;
    return !m->odd;
}

/* <count> times <length, 2 bytes> <set>. Returns what follows, or NULL */
static const uint8_t *take_sets(mov *m, const uint8_t *p, const uint8_t *end, int count, int use) {
    for (; count > 0; count--) {
        if (end - p < 2) return NULL;
        const size_t n = (size_t)(p[0] << 8 | p[1]);
        p += 2;
        if ((size_t)(end - p) < n) return NULL;
        if (use) {
            if (m->sets_n + n + 4 > sizeof m->sets || !fits(m, p, n)) return NULL;
            memcpy(m->sets + m->sets_n, START, 4);
            memcpy(m->sets + m->sets_n + 4, p, n);
            m->sets_n += n + 4;
        }
        p += n;
    }
    return p;
}

static int is_deep(int profile) { return profile == 110 || profile == 122 || profile == 244; }      /* H.264: more than 8 bit, or not 4:2:0 */

static int read_avcc(mov *m, const uint8_t *b, size_t n) {
    const uint8_t *end = b + n, *p;
    if (n < 7) return 0;
    if (is_deep(b[1])) return -1;
    m->length_bytes = (b[4] & 3) + 1;
    return (p = take_sets(m, b + 6, end, b[5] & 31, 1)) && p < end && take_sets(m, p + 1, end, p[0], 1);
}

static int read_hvcc(mov *m, const uint8_t *b, size_t n) {
    const uint8_t *end = b + n, *p = b + 23;
    if (n < 23) return 0;
    if ((b[16] & 3) != 1 || (b[17] & 7) || (b[18] & 7)) return -1;
    m->length_bytes = (b[21] & 3) + 1;
    for (int i = 0; i < b[22]; i++) {
        if (end - p < 3) return 0;
        const int type = p[0] & 63;
        if (!(p = take_sets(m, p + 3, end, p[1] << 8 | p[2], type >= VPS && type <= PPS))) return 0;
    }
    return 1;
}

/* 1; 0: broken; -1: another format */
static int read_config(mov *m, part_of stbl, int codec, source *s) {
    uint8_t b[CONFIG_MAX];
    part_of desc, config, shape;
    if (!box_find(m->fd, stbl, "stsd", 0, &desc)) return 0;
    desc.at += ENTRY_HEAD;
    if (!box_find(m->fd, desc, codec == SOURCE_H264 ? "avcC" : "hvcC", 0, &config)) return 0;
    if (box_find(m->fd, desc, "pasp", 0, &shape) && box_get(m->fd, shape, 0, b, 8) && be32(b) < 1 << 20 && be32(b + 4) < 1 << 20) {
        s->wide = (int)be32(b);
        s->high = (int)be32(b + 4);
    }
    const int64_t n = config.end - config.at;
    if (n > CONFIG_MAX || !box_get(m->fd, config, 0, b, (size_t)n)) return 0;
    return codec == SOURCE_H264 ? read_avcc(m, b, (size_t)n) : read_hvcc(m, b, (size_t)n);
}

/* The video's index: the first track that is one */
static int find_video(int fd, part_of *stbl, uint32_t *scale) {
    part_of file = { 0, lseek(fd, 0, SEEK_END) }, index, trak, media, box, info;
    uint8_t b[24];
    if (!box_find(fd, file, "moov", 0, &index)) return 0;
    for (int i = 0; box_find(fd, index, "trak", i, &trak); i++) {
        if (!box_find(fd, trak, "mdia", 0, &media) || !box_find(fd, media, "hdlr", 0, &box) || !box_get(fd, box, 0, b, 12) || memcmp(b + 8, "vide", 4)) continue;
        if (!box_find(fd, media, "mdhd", 0, &box) || !box_get(fd, box, 0, b, sizeof b)) return 0;
        *scale = be32(b + (b[0] == 1 ? 20 : 12));
        return box_find(fd, media, "minf", 0, &info) && box_find(fd, info, "stbl", 0, stbl);
    }
    return 0;
}

/* The lengths before the parts become start codes. The picture is at `from`; what is before it is free. 0: broken */
static size_t with_start_codes(mov *m, uint8_t *out, size_t cap, const uint8_t *from, size_t n) {
    const int length_bytes = m->length_bytes;
    size_t used = 0;
    for (size_t i = 0; i < n;) {
        size_t part = 0;
        if (n - i < (size_t)length_bytes) return 0;
        for (int k = 0; k < length_bytes; k++) part = part << 8 | from[i++];
        if (part > n - i || used + 4 + part > cap || out + used + 4 > from + i || !fits(m, from + i, part)) return 0;
        memcpy(out + used, START, 4);
        memmove(out + used + 4, from + i, part);
        used += 4 + part;
        i += part;
    }
    return used;
}

static int read_picture(mov *m, source_picture *p) {
    enum { GROWS = 1024 /* lengths shorter than a start code: room for them */ };
    const size_t sets = m->at.key ? m->sets_n : 0, gap = m->length_bytes < 4 ? GROWS : 0, n = m->at.size;
    if (sets + gap + n > p->cap || pread(m->fd, p->data + sets + gap, n, (off_t)m->at.at) != (ssize_t)n) return 0;
    memcpy(p->data, m->sets, sets);
    const size_t body = with_start_codes(m, p->data + sets, p->cap - sets, p->data + sets + gap, n);
    p->len = sets + body;
    return body > 0 && m->size.w;
}

static int mov_next(source *s, source_picture *p) {
    mov *m = s->own;
    while (m->more > 0) {
        const int64_t us = track_us(&m->t, &m->at);
        const int take = m->at.size && us >= m->lead;
        p->us = us;
        p->decode_us = track_decode_us(&m->t, &m->at);
        p->key = m->at.key;
        if (take && !read_picture(m, p)) { m->more = -1; break; }
        m->more = track_step(&m->t, &m->at);
        if (take) return NEXT_PICTURE;
    }
    return m->more < 0 ? NEXT_BAD : NEXT_END;
}

static int mov_jump(source *s, int64_t us) {
    mov *m = s->own;
    m->more = track_find(&m->t, us, &m->at);
    m->lead = m->more ? track_us(&m->t, &m->at) : 0;
    return m->more ? 0 : -1;
}

static void mov_close(source *s) {
    mov *m = s->own;
    if (m->fd >= 0) close(m->fd);
    free(m);
}

/* Some have the size only in the pictures: look at the first one */
static int find_size(mov *m) {
    enum { MOST = 8 << 20, MORE = SETS_MAX + 1024 };
    if (m->size.w) return 1;
    if (m->at.size > MOST) return 0;
    source_picture p = { .cap = m->at.size + MORE };
    if (!(p.data = malloc(p.cap))) return 0;
    const int good = read_picture(m, &p);
    free(p.data);
    return good;
}

int mov_open(source *s, const char *path, const char **why) {
    const movie is = movie_read(path);
    part_of stbl;
    uint32_t scale = 0;
    *why = movie_why(&is);
    if (is.is != MOVIE_GOOD) return SOURCE_BAD;
    *why = "Its index is broken";
    mov *m = calloc(1, sizeof *m);
    if (!m) { *why = "No memory"; return SOURCE_BAD; }
    m->codec = strcmp(is.codec, "H.264") ? SOURCE_H265 : SOURCE_H264;
    *s = (source){ .codec = m->codec, .us = is.ms * 1000,
                   .next = mov_next, .jump = mov_jump, .close = mov_close, .own = m };
    m->fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    int good = m->fd >= 0 && find_video(m->fd, &stbl, &scale) ? read_config(m, stbl, s->codec, s) : 0;
    if (good < 0) *why = "Its format cannot be played here";
    if (good > 0) good = track_open(&m->t, m->fd, stbl, scale) && mov_jump(s, 0) == 0 && find_size(m);
    if (m->odd) *why = m->odd;
    if (good > 0) {
        s->w = m->size.w;
        s->h = m->size.h > SHOWN_MAX_H ? SHOWN_MAX_H : m->size.h;       /* nobody said that the last 8 lines are none */
        s->coded_w = m->size.coded_w;
        s->coded_h = m->size.coded_h;
        s->reorders = track_reorders(&m->t);
        s->frame_us = s->us / m->t.pictures > 1000 ? s->us / m->t.pictures : 1000;
        return SOURCE_OK;
    }
    source_close(s);
    return SOURCE_BAD;
}
