/*
 * fpvos_video.h — the video modes there are, and which of them an air unit has. As in fpvOS's own receiver (kestrel-gnd's kFpvModes).
 *
 * Asked for is a size and a rate. The rate is not always the one that comes: 120 at 16:9 is 100 with most, the stock ones too, so a mode has both. kestrel-air lists its modes in its info (`modes=`, `4x3=`); one that does not has the usual ones and those its info has a key for.
 *
 * Pure logic with no I/O, for the host test.
 *
 * Parts of this file are ported from kestrel-gnd, the receiver of fpvOS (https://github.com/gehee/kestrel-gnd):
 * the video modes of radio/ar8030_sky.cpp.
 * Copyright (C) 2026 gehee and the kestrel-gnd contributors.
 * Those parts are free software under the GNU General Public License, version 3, as published by the Free
 * Software Foundation, and come WITHOUT ANY WARRANTY; see LICENSES/GPL-3.0-only.txt. Changed for this mod
 * since 2026-12-28.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only
 */
#ifndef FPVOS_VIDEO_H
#define FPVOS_VIDEO_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "ar8030_stream.h"

/* What a mode takes in an air unit that does not list its modes */
enum { FPVOS_VIDEO_ALL, FPVOS_VIDEO_LISTED, FPVOS_VIDEO_50, FPVOS_VIDEO_720P90, FPVOS_VIDEO_864P120, FPVOS_VIDEO_864P144, FPVOS_VIDEO_1080P120 };

static const struct {
    const char *label;
    ar8030_picture_mode ask;
    unsigned fps;               /* what comes */
    int      need;              /* FPVOS_VIDEO_* */
} k_fpvos_video[] = {
    { "720p 50",        { 1280u, 720u, 50u },   50u,  FPVOS_VIDEO_50 },
    { "720p 60",        { 1280u, 720u, 60u },   60u,  FPVOS_VIDEO_ALL },
    { "720p 90",        { 1280u, 720u, 90u },   90u,  FPVOS_VIDEO_720P90 },
    { "720p 100",       { 1280u, 720u, 120u },  100u, FPVOS_VIDEO_ALL },
    { "864p 120",       { 1536u, 864u, 120u },  120u, FPVOS_VIDEO_864P120 },
    { "864p 144",       { 1536u, 864u, 144u },  144u, FPVOS_VIDEO_864P144 },
    { "1080p 50",       { 1920u, 1080u, 50u },  50u,  FPVOS_VIDEO_50 },
    { "1080p 60",       { 1920u, 1080u, 60u },  60u,  FPVOS_VIDEO_ALL },
    { "1080p 100",      { 1920u, 1080u, 120u }, 100u, FPVOS_VIDEO_ALL },
    { "1080p 120",      { 1856u, 1044u, 120u }, 120u, FPVOS_VIDEO_1080P120 },
    { "4:3  720p 50",   { 960u, 720u, 50u },    50u,  FPVOS_VIDEO_LISTED },
    { "4:3  720p 60",   { 960u, 720u, 60u },    60u,  FPVOS_VIDEO_LISTED },
    { "4:3  720p 90",   { 960u, 720u, 90u },    90u,  FPVOS_VIDEO_LISTED },
    { "4:3  720p 100",  { 960u, 720u, 100u },   100u, FPVOS_VIDEO_LISTED },
    { "4:3  720p 120",  { 960u, 720u, 120u },   120u, FPVOS_VIDEO_LISTED },
    { "4:3  864p 120",  { 1152u, 864u, 120u },  120u, FPVOS_VIDEO_LISTED },
    { "4:3  1080p 50",  { 1408u, 1056u, 50u },  50u,  FPVOS_VIDEO_LISTED },
    { "4:3  1080p 60",  { 1408u, 1056u, 60u },  60u,  FPVOS_VIDEO_LISTED },
    { "4:3  1080p 100", { 1408u, 1056u, 100u }, 100u, FPVOS_VIDEO_LISTED },
    { "4:3  1080p 120", { 1408u, 1056u, 120u }, 120u, FPVOS_VIDEO_LISTED },
};
#define FPVOS_VIDEOS        ((int)(sizeof k_fpvos_video / sizeof k_fpvos_video[0]))
#define FPVOS_VIDEO_DEFAULT 7 /* 1080p 60 */
#define FPVOS_VIDEO_720     1 /* 720p 60 */

/* The row of a mode as it is asked for; -1: there is none */
static inline int fpvos_video_row(const ar8030_picture_mode *m) {
    for (int i = 0; i < FPVOS_VIDEOS; i++)
        if (k_fpvos_video[i].ask.width == m->width && k_fpvos_video[i].ask.height == m->height && k_fpvos_video[i].ask.fps == m->fps) return i;
    return -1;
}

/* The pictures a second that come when `m` is asked for */
static inline unsigned fpvos_video_fps(const ar8030_picture_mode *m) {
    const int i = fpvos_video_row(m);
    return i < 0 ? m->fps : k_fpvos_video[i].fps;
}

/* What to ask for to get the mode that comes now again */
static inline ar8030_picture_mode fpvos_video_ask(ar8030_picture_mode is) {
    if (fpvos_video_row(&is) >= 0) return is;
    for (int i = 0; i < FPVOS_VIDEOS; i++)
        if (k_fpvos_video[i].ask.width == is.width && k_fpvos_video[i].ask.height == is.height && k_fpvos_video[i].fps == is.fps) return k_fpvos_video[i].ask;
    return is;
}

/* "1280x720@90" up to `n` characters, a longer text may follow after a ':'. Returns the row, -1: it is none of them */
static inline int fpvos_video_parse(const char *s, size_t n) {
    char t[24];
    ar8030_picture_mode m;
    int at = 0;
    const char *colon = memchr(s, ':', n);
    if (colon) n = (size_t)(colon - s);
    if (n >= sizeof t) return -1;
    memcpy(t, s, n);
    t[n] = 0;
    return sscanf(t, "%5ux%5u@%3u%n", &m.width, &m.height, &m.fps, &at) == 3 && (size_t)at == n ? fpvos_video_row(&m) : -1;
}

/* A list of them, as in the air unit's info: bit i for row i */
static inline uint32_t fpvos_video_list(const char *s, const char *end) {
    uint32_t all = 0u;
    while (s < end) {
        const char *to = memchr(s, ',', (size_t)(end - s));
        if (!to) to = end;
        const int i = fpvos_video_parse(s, (size_t)(to - s));
        if (i >= 0) all |= 1u << i;
        s = to + 1;
    }
    return all;
}

/* The rows of those that take one thing */
static inline uint32_t fpvos_video_need(int need) {
    uint32_t all = 0u;
    for (int i = 0; i < FPVOS_VIDEOS; i++) all |= (uint32_t)(k_fpvos_video[i].need == need) << i;
    return all;
}

#endif /* FPVOS_VIDEO_H */
