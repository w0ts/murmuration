/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "preview.h"

#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <unistd.h>

#include "guard.h"
#include "source.h"

enum { TOO_LONG_S = 20, INPUT_MOST = 2 << 20 };
/* Measured with FFmpeg 2.8, all that it has in memory at most: 4.4 MB for 720 x 576, 5.6 for 1280 x 720, 8.9 for 1920 x 1080 (H.264 and
   H.265), 13.3 there with an encoded picture of 1.9 MB. So: the program, two pictures, and the encoded one twice.
   What must stay for the others is what must stay while a recording plays (guard.h): this takes a second, nothing receives or flies, and
   when the memory runs out this program ends first */
enum { PROGRAM_KB = 4 * 1024, OTHERS_KB = 20 * 1024 /* for the empty ones, see stands_alone() */ };
enum { DARK = 24, FLAT = 6 };       /* brightness, and how much it differs: such a picture says nothing */

typedef struct { int w, h; uint8_t rgb[PREVIEW_W * PREVIEW_H * 2]; int says; } small;

static char g_file[512], g_new[520];

static int write_it(const small *s) {
    const int w = s ? s->w : 0, h = s ? s->h : 0;
    const uint8_t head[8] = { 'T', 'G', 'P', '1', (uint8_t)w, (uint8_t)(w >> 8), (uint8_t)h, (uint8_t)(h >> 8) };
    FILE *f = fopen(g_new, "wbe");
    if (!f) return 0;
    const size_t n = (size_t)(w * h * 2);
    const int good = fwrite(head, 1, sizeof head, f) == sizeof head && (!n || fwrite(s->rgb, 1, n, f) == n);
    if (fclose(f) != 0 || !good || rename(g_new, g_file) != 0) { unlink(g_new); return 0; }
    return 1;
}

/* It was told to end: not this recording's fault, so it is asked for again */
static void on_end(int sig) { (void)sig; unlink(g_new); unlink(g_file); _exit(PREVIEW_NOT_NOW); }

static int mean(const uint8_t *p, int stride, int x0, int x1, int y0, int y1) {
    uint32_t sum = 0;
    for (int y = y0; y < y1; y++) for (int x = x0; x < x1; x++) sum += p[y * stride + x];
    return (int)(sum / (uint32_t)((x1 - x0) * (y1 - y0)));
}

static int clip8(int v) { return v < 0 ? 0 : v > 255 ? 255 : v; }

/* BT.709, or BT.601 for small pictures, in 1/1024 */
static void colour(uint8_t *to, int y, int u, int v, const soft_picture *p) {
    const int hd = p->h >= 720, k = p->full ? 1024 : 1192, c = p->full ? 1024 : 1166;
    const int l = p->full ? y * k : (y - 16) * k, a = (u - 128) * c / 1024, b = (v - 128) * c / 1024;
    const int red = clip8((l + b * (hd ? 1613 : 1436)) / 1024), green = clip8((l - a * (hd ? 192 : 352) - b * (hd ? 479 : 731)) / 1024), blue = clip8((l + a * (hd ? 1900 : 1815)) / 1024);
    const unsigned px = (unsigned)(red >> 3) << 11 | (unsigned)(green >> 2) << 5 | (unsigned)(blue >> 3);
    to[0] = (uint8_t)px;
    to[1] = (uint8_t)(px >> 8);
}

/* Each pixel is the mean of what it covers */
static void make_small(small *s, const soft_picture *p, int wide, int high) {
    if (wide <= 0 || high <= 0 || wide > 3LL * high || high > 3LL * wide) wide = high = 1;
    const int64_t x = (int64_t)p->w * wide, y = (int64_t)p->h * high;
    s->w = x * PREVIEW_H >= y * PREVIEW_W ? PREVIEW_W : (int)(PREVIEW_H * x / y);
    s->h = s->w == PREVIEW_W ? (int)(PREVIEW_W * y / x) : PREVIEW_H;
    if (s->w < 2) s->w = 2;
    if (s->h < 2) s->h = 2;
    int64_t sum = 0, squares = 0;
    for (int j = 0; j < s->h; j++) for (int i = 0; i < s->w; i++) {
        int x0 = i * p->w / s->w, x1 = (i + 1) * p->w / s->w, y0 = j * p->h / s->h, y1 = (j + 1) * p->h / s->h;
        if (x1 <= x0) x1 = x0 + 1;
        if (y1 <= y0) y1 = y0 + 1;
        const int l = mean(p->y, p->stride, x0, x1, y0, y1), cx = x0 / 2 < p->w / 2 ? x0 / 2 : p->w / 2 - 1, cy = y0 / 2 < p->h / 2 ? y0 / 2 : p->h / 2 - 1;
        const int cx1 = x1 / 2 > cx ? x1 / 2 : cx + 1, cy1 = y1 / 2 > cy ? y1 / 2 : cy + 1;
        colour(s->rgb + (j * s->w + i) * 2, l, mean(p->u, p->stride_uv, cx, cx1, cy, cy1), mean(p->v, p->stride_uv, cx, cx1, cy, cy1), p);
        sum += l;
        squares += (int64_t)l * l;
    }
    const int64_t n = (int64_t)s->w * s->h, middle = sum / n;
    s->says = middle > DARK && squares / n - middle * middle > FLAT * FLAT;
}

/* H.265 pictures that others can follow from the middle name the ones before them. For each the library makes an empty one of full
   size: 30 MB and not 10. The first of a file is taken as it is */
static int stands_alone(int codec, const uint8_t *data, size_t n) {
    for (size_t i = 0; i + 4 < n; i++) {
        if (data[i] || data[i + 1] || data[i + 2] != 1) continue;
        const int kind = codec == SOURCE_H264 ? data[i + 3] & 31 : data[i + 3] >> 1 & 63;
        if (codec == SOURCE_H264 ? kind >= 1 && kind <= 5 : kind < 32) return codec == SOURCE_H264 ? kind == 5 : kind == 19 || kind == 20;
        i += 3;
    }
    return 0;
}

static const char *no_room(const source *s, size_t encoded, int alone) {
    const long long w = s->w > 0 ? s->w : 1920, h = s->h > 0 ? s->h : 1088, bytes = 2 * (w * h * 3 / 2 + (long long)encoded);
    return guard_memory_but((int)(PROGRAM_KB + bytes / 1024 + (alone ? 0 : OTHERS_KB)), LEAVE_MB);
}

/* From the middle of the flight; where that shows nothing, from elsewhere. `why`: there was no room for it, so there may be one later */
static int find_picture(source *s, small *best, const char **why) {
    static uint8_t data[INPUT_MOST];
    static const int THIRDS[] = { 1, 2, 0 };
    int have = 0;
    for (size_t i = 0; i < sizeof THIRDS / sizeof *THIRDS && !(have && best->says); i++) {
        source_picture p = { .data = data, .cap = sizeof data };
        soft_picture raw;
        small one;
        if (s->jump(s, s->us * THIRDS[i] / 3) != 0 || s->next(s, &p) != NEXT_PICTURE || !p.key) continue;
        const int alone = stands_alone(s->codec, p.data, p.len);
        if (THIRDS[i] && !alone) continue;
        if ((*why = no_room(s, p.len, alone))) return have;
        if (!soft_decode(p.data, (int)p.len, &raw)) continue;
        make_small(&one, &raw, s->wide, s->high);
        if (!have || one.says) *best = one;
        have = 1;
    }
    return have;
}

/* The marker stays, unless the card was pulled */
static int none(const char *video) {
    if (access(video, R_OK) == 0) return PREVIEW_NONE;
    unlink(g_file);
    return PREVIEW_NOT_NOW;
}

/* On stdout for Home, which puts it into the log; the caller ends with _exit() */
static void say(const char *why) {
    fprintf(stderr, "picture: %s\n", why);
    printf("%s\n", why);
    (void)fflush(stdout);
}

int preview_make(const char *video, const char *picture) {
    static small best;
    source s;
    const char *why = guard_aircraft();
    if (!why) why = guard_memory_but(PROGRAM_KB, LEAVE_MB);
    if (why) { say(why); return PREVIEW_NOT_NOW; }
    if (snprintf(g_file, sizeof g_file, "%s", picture) >= (int)sizeof g_file) return PREVIEW_NOT_NOW;
    snprintf(g_new, sizeof g_new, "%s.new", g_file);
    (void)setpriority(PRIO_PROCESS, 0, 19);
    if (!write_it(NULL)) { say("It cannot be written"); return PREVIEW_NOT_NOW; }   /* first: should the library crash on it, it is not tried again */
    (void)signal(SIGTERM, on_end);
    alarm(TOO_LONG_S);
    if (source_open(&s, video, &why) != SOURCE_OK) { say(why); return none(video); }
    if (!soft_open(s.codec)) { unlink(g_file); say("These goggles have no library for it"); return PREVIEW_NEVER; }
    const int found = find_picture(&s, &best, &why);
    if (!found && why) { unlink(g_file); say(why); return PREVIEW_NOT_NOW; }
    if (!found) { say("No picture in the recording can be read"); return none(video); }
    (void)signal(SIGTERM, SIG_IGN);
    return write_it(&best) ? PREVIEW_MADE : PREVIEW_NONE;
}
