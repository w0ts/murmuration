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

#include "out_av.h"

enum { FREE, TAKEN, ON_SCREEN, MANY = 16 };

static struct { AVCodecContext *c; AVFrame *f[MANY]; int state[MANY], n, open, works, came; void (*wake)(void); FILE *log; } o;

static int64_t g_us = 1000000;
static int made_up(void) { static int is = -1; if (is < 0) is = getenv("PLAYER_CLOCK") != NULL; return is; }

int64_t av_clock_us(void) {
    struct timespec t;
    if (made_up()) return ++g_us;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000000 + t.tv_nsec / 1000;
}

int av_poll(struct pollfd *p, nfds_t n, int ms) {
    if (!made_up()) return poll(p, n, ms);
    const int r = poll(p, n, 0);
    if (r == 0) g_us += (int64_t)ms * 1000;
    return r;
}

int av_open_it(int is_h265, int reorders, int pictures, void (*wake)(void)) {
    if (pictures > MANY) return -1;
    o.wake = wake;
    const AVCodec *codec = avcodec_find_decoder(is_h265 ? AV_CODEC_ID_HEVC : AV_CODEC_ID_H264);
    if (!codec || !(o.c = avcodec_alloc_context3(codec))) return -1;
    o.c->thread_count = 1;
    if (!reorders) o.c->flags |= AV_CODEC_FLAG_LOW_DELAY;
    if (avcodec_open2(o.c, codec, NULL) < 0) return -1;
    o.n = pictures;
    for (int i = 0; i < o.n; i++) o.f[i] = av_frame_alloc();
    o.log = fopen(getenv("PLAYER_SHOWN"), "w");
    o.open = 1;
    return o.log ? 0 : -1;
}

static int unused(void) {
    for (int i = 0; i < o.n; i++) if (o.state[i] == FREE) return i;
    return -1;
}

int av_room(void) { return unused() >= 0 && !o.works; }

int av_give(const uint8_t *data, size_t len, uint32_t number) {
    AVPacket *p = av_packet_alloc();
    av_new_packet(p, (int)len);
    memcpy(p->data, data, len);
    p->pts = number;
    const int r = avcodec_send_packet(o.c, p);
    av_packet_free(&p);
    if (getenv("PLAYER_SLOW")) { usleep((useconds_t)atoi(getenv("PLAYER_SLOW"))); o.works = 1; }     /* the goggles' works beside us, one after the other */
    if (r < 0 && r != AVERROR(EAGAIN)) fprintf(stderr, "decoder: refused %u\n", number);
    o.wake();
    return r == AVERROR(EAGAIN) ? -1 : 0;
}

int av_ready(uint32_t *number) {
    const int i = unused();
    o.works = 0;
    if (i < 0 || avcodec_receive_frame(o.c, o.f[i]) != 0) return -1;
    if (getenv("PLAYER_MUTE") && o.came++ >= atoi(getenv("PLAYER_MUTE"))) { av_frame_unref(o.f[i]); o.wake(); return -1; }
    o.state[i] = TAKEN;
    *number = (uint32_t)o.f[i]->pts;
    return i;
}

void av_drop(int i) { if (o.state[i] != TAKEN) abort(); av_frame_unref(o.f[i]); o.state[i] = FREE; o.wake(); }

void av_show(int i) {
    uint32_t sum = 1;
    if (o.state[i] != TAKEN) abort();
    for (int k = 0; k < o.n; k++) if (o.state[k] == ON_SCREEN) { av_frame_unref(o.f[k]); o.state[k] = FREE; }
    o.state[i] = ON_SCREEN;
    for (int y = 0; y < o.f[i]->height; y++) sum = (uint32_t)av_adler32_update(sum, o.f[i]->data[0] + y * o.f[i]->linesize[0], (unsigned)o.f[i]->width);
    fprintf(o.log, "%lld %08x\n", (long long)av_clock_us() / 1000, sum);
    fflush(o.log);
}

void av_close_it(void) {
    if (!o.open) return;
    for (int i = 0; i < o.n; i++) av_frame_free(&o.f[i]);
    avcodec_free_context(&o.c);
    fprintf(o.log, "closed\n");
    fclose(o.log);
}
