/* The player's decoder and screen for the tests on the Mac: libavcodec, with as few pictures as the goggles' decoder gets, never
 * told that the end has come, and a list of what was shown in PLAYER_SHOWN: <our time, ms> <checksum of the brightness>.
 * PLAYER_SLOW: us that each picture takes. PLAYER_MUTE: after so many no picture comes out. PLAYER_CLOCK: the player's time is made up: it goes on only while the player waits, by as much as
 * it waits (and 1 us with each look at the clock: a player that does not wait must not stand still). What the Mac does besides counts for nothing.   SPDX-License-Identifier: AGPL-3.0-or-later */
#include <libavcodec/avcodec.h>
#include <libavutil/adler32.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "out.h"

enum { FREE, TAKEN, ON_SCREEN };

static struct { AVCodecContext *c; AVFrame *f[PICTURES_MAX]; int state[PICTURES_MAX], n, wake, open, works, came; FILE *log; } o;

/* player.sh builds the player with these two in place of the system's */
#undef clock_gettime
#undef poll
int clock_gettime(clockid_t which, struct timespec *t);
int poll(struct pollfd *p, nfds_t n, int ms);
static int64_t g_us = 1000000;
static int made_up(void) { static int is = -1; if (is < 0) is = getenv("PLAYER_CLOCK") != NULL; return is; }

int player_clock(clockid_t which, struct timespec *t) {
    if (!made_up()) return clock_gettime(which, t);
    if (which != CLOCK_MONOTONIC) abort();
    g_us++;
    *t = (struct timespec){ .tv_sec = g_us / 1000000, .tv_nsec = g_us % 1000000 * 1000 };
    return 0;
}

int player_poll(struct pollfd *p, nfds_t n, int ms) {
    if (!made_up()) return poll(p, n, ms);
    const int r = poll(p, n, 0);
    if (r == 0) g_us += (int64_t)ms * 1000;
    return r;
}

static int g_pictures = PICTURES;
void out_take_pictures(int n) { g_pictures = n; }
int out_pictures(void) { const char *s = getenv("PLAYER_PICTURES"); return s ? atoi(s) : g_pictures; }
int out_keeps(void) { return out_pictures() > PICTURES_ITS ? out_pictures() - PICTURES_ITS : 1; }

int out_needs_kb(const source *s) { (void)s; return out_pictures() * PICTURE_KB + INPUTS * (INPUT_BYTES / 1024); }

int out_open(const source *s, int wake, const char **why) {
    o.wake = wake;
    *why = "no libavcodec";
    const AVCodec *codec = avcodec_find_decoder(s->codec == SOURCE_H264 ? AV_CODEC_ID_H264 : AV_CODEC_ID_HEVC);
    if (!codec || !(o.c = avcodec_alloc_context3(codec))) return -1;
    o.c->thread_count = 1;
    if (!s->reorders) o.c->flags |= AV_CODEC_FLAG_LOW_DELAY;
    if (avcodec_open2(o.c, codec, NULL) < 0) return -1;
    o.n = out_pictures();
    for (int i = 0; i < o.n; i++) o.f[i] = av_frame_alloc();
    o.log = fopen(getenv("PLAYER_SHOWN"), "w");
    o.open = 1;
    return o.log ? 0 : -1;
}

static void awake(void) { if (write(o.wake, "x", 1) < 0) return; }        /* as DJI's threads do */

static int unused(void) {
    for (int i = 0; i < o.n; i++) if (o.state[i] == FREE) return i;
    return -1;
}

int out_room(void) { return unused() >= 0 && !o.works; }

int out_give(const uint8_t *data, size_t len, uint32_t number) {
    AVPacket *p = av_packet_alloc();
    av_new_packet(p, (int)len);
    memcpy(p->data, data, len);
    p->pts = number;
    const int r = avcodec_send_packet(o.c, p);
    av_packet_free(&p);
    if (getenv("PLAYER_SLOW")) { usleep((useconds_t)atoi(getenv("PLAYER_SLOW"))); o.works = 1; }     /* the goggles' works beside us, one after the other */
    if (r < 0 && r != AVERROR(EAGAIN)) fprintf(stderr, "decoder: refused %u\n", number);
    awake();
    return r == AVERROR(EAGAIN) ? -1 : 0;
}

int out_ready(uint32_t *number) {
    const int i = unused();
    o.works = 0;
    if (i < 0 || avcodec_receive_frame(o.c, o.f[i]) != 0) return -1;
    if (getenv("PLAYER_MUTE") && o.came++ >= atoi(getenv("PLAYER_MUTE"))) { av_frame_unref(o.f[i]); awake(); return -1; }
    o.state[i] = TAKEN;
    *number = (uint32_t)o.f[i]->pts;
    return i;
}

void out_drop(int i) { if (o.state[i] != TAKEN) abort(); av_frame_unref(o.f[i]); o.state[i] = FREE; awake(); }

void out_show(int i) {
    struct timespec t;
    uint32_t sum = 1;
    if (o.state[i] != TAKEN) abort();
    for (int k = 0; k < o.n; k++) if (o.state[k] == ON_SCREEN) { av_frame_unref(o.f[k]); o.state[k] = FREE; }
    o.state[i] = ON_SCREEN;
    for (int y = 0; y < o.f[i]->height; y++) sum = (uint32_t)av_adler32_update(sum, o.f[i]->data[0] + y * o.f[i]->linesize[0], (unsigned)o.f[i]->width);
    (void)player_clock(CLOCK_MONOTONIC, &t);
    fprintf(o.log, "%lld %08x\n", (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000, sum);
    fflush(o.log);
}

void out_close(void) {
    if (!o.open) return;
    for (int i = 0; i < o.n; i++) av_frame_free(&o.f[i]);
    avcodec_free_context(&o.c);
    fprintf(o.log, "closed\n");
    fclose(o.log);
}
