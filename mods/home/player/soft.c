/*
 * soft.c: one picture by the processor, with the libavcodec that DJI's firmware has (01.00.1600: FFmpeg 2.x, H.264 and H.265).
 * DJI changed its AVPacket: the length is at 0x2c, not at 0x20. So only the library itself writes a packet's length here, and
 * of all structures only fields are used whose place is the same in the disassembly of DJI's and in FFmpeg's own headers.
 * avcodec_version() must not be called: in DJI's it ends the program. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "preview.h"
#include "source.h"

enum { PACKET_ROOM = 512 /* it has 0x88 bytes */, PACKET_DATA = 0x18 };
enum { FRAME_LINES = 0x40, FRAME_W = 0x68, FRAME_H = 0x6c, FRAME_FORMAT = 0x74, YUV420P = 0, YUVJ420P = 12 };

static struct {
    void (*register_all)(void);
    void *(*find)(const char *name);
    void *(*context)(const void *codec);
    int (*open)(void *context, const void *codec, void **options);
    void *(*frame)(void);
    void (*init_packet)(void *packet);
    int (*new_packet)(void *packet, int n);
    void (*free_packet)(void *packet);
    void (*flush)(void *context);
    int (*decode)(void *context, void *frame, int *got, const void *packet);
} L;
static void *g_context, *g_frame;

#ifdef TG_HOST
static const char *library(void) { return getenv("PLAYER_AVCODEC"); }
#else
static const char *library(void) { return "/system/lib64/libavcodec.so"; }
#endif

static int find_all(void) {
    const char *path = library();
    if (!path || !soft_known(path)) return 0;               /* before it is loaded: that runs code of it too */
    void *codec = dlopen(path, RTLD_NOW), *util = dlopen("libavutil.so", RTLD_NOW);
    const struct { void *lib; const char *name; void *to; } F[] = {
        { codec, "avcodec_register_all", &L.register_all }, { codec, "avcodec_find_decoder_by_name", &L.find },
        { codec, "avcodec_alloc_context3", &L.context },    { codec, "avcodec_open2", &L.open },
        { util, "av_frame_alloc", &L.frame },               { codec, "av_init_packet", &L.init_packet },
        { codec, "av_new_packet", &L.new_packet },          { codec, "av_free_packet", &L.free_packet },
        { codec, "avcodec_flush_buffers", &L.flush },
        { codec, "avcodec_decode_video2", &L.decode },
    };
    for (size_t i = 0; i < sizeof F / sizeof *F; i++) {
        void *f = F[i].lib ? dlsym(F[i].lib, F[i].name) : NULL;
        if (!f) { fprintf(stderr, "picture: missing %s\n", F[i].name); return 0; }
        memcpy(F[i].to, &f, sizeof f);
    }
    return 1;
}

int soft_open(int codec) {
    if (!find_all()) return 0;
    L.register_all();
    const void *c = L.find(codec == SOURCE_H264 ? "h264" : "hevc");
    if (!c || !(g_context = L.context(c)) || !(g_frame = L.frame())) return 0;
    return L.open(g_context, c, NULL) >= 0;
}

static int field(int at) { int v; memcpy(&v, (const uint8_t *)g_frame + at, sizeof v); return v; }

static int result(soft_picture *out) {
    const uint8_t *plane[3];
    const int format = field(FRAME_FORMAT);
    memcpy(plane, g_frame, sizeof plane);
    *out = (soft_picture){ plane[0], plane[1], plane[2], field(FRAME_LINES), field(FRAME_LINES + 4), field(FRAME_W), field(FRAME_H), format == YUVJ420P };
    return (format == YUV420P || format == YUVJ420P) && plane[0] && plane[1] && plane[2] && out->w > 1 && out->h > 1 && out->w <= out->stride && out->w / 2 <= out->stride_uv;
}

int soft_decode(const uint8_t *data, int n, soft_picture *out) {
    union { uint8_t room[PACKET_ROOM]; long long whole; } packet = { { 0 } }, none = { { 0 } };
    int got = 0;
    void *to;
    L.flush(g_context);                     /* it was told of an end before */
    if (L.new_packet(&packet, n) != 0) return 0;
    memcpy(&to, packet.room + PACKET_DATA, sizeof to);
    memcpy(to, data, (size_t)n);
    int r = L.decode(g_context, g_frame, &got, &packet);
    L.free_packet(&packet);
    L.init_packet(&none);                   /* an empty one: give what you still have */
    for (int i = 0; i < 4 && r >= 0 && !got; i++) r = L.decode(g_context, g_frame, &got, &none);
    return got && result(out);
}
