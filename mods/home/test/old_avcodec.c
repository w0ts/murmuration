/* The functions of libavcodec that FFmpeg 2.x has, as DJI's, and today's has not: for preview_test.py. The rest is found in today's,
 * which this one is linked to. OLD_CRASHES: it dies on every picture. OLD_SLOW: s.   SPDX-License-Identifier: AGPL-3.0-or-later */
#include <libavcodec/avcodec.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

void avcodec_register_all(void);
void av_free_packet(AVPacket *p);
int avcodec_decode_video2(AVCodecContext *c, AVFrame *f, int *got, const AVPacket *p);

/* OLD_LOADED: a file that says it was loaded */
__attribute__((constructor)) static void loaded(void) {
    const char *name = getenv("OLD_LOADED");
    FILE *f = name ? fopen(name, "w") : NULL;
    if (f) fclose(f);
}

void avcodec_register_all(void) { }
void av_free_packet(AVPacket *p) { av_packet_unref(p); }
int avcodec_decode_video2(AVCodecContext *c, AVFrame *f, int *got, const AVPacket *p) {
    if (getenv("OLD_CRASHES")) abort();
    if (getenv("OLD_SLOW")) sleep((unsigned)atoi(getenv("OLD_SLOW")));
    const int r = avcodec_send_packet(c, p->size ? p : NULL);
    *got = avcodec_receive_frame(c, f) == 0;
    return r < 0 && r != AVERROR_EOF ? r : p->size;
}
