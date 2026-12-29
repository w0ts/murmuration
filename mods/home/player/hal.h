/*
 * hal.h: the part of DJI's libraries that decodes and shows pictures. Names, offsets and order of calls are those that
 * PC Display (hwdec.c, dispout.c) and fpvOS (video_out.c) use on the goggles: firmware 01.00.1600.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef PLAYER_HAL_H
#define PLAYER_HAL_H

#include <stdint.h>

/* descriptors: an encoded picture (STRM), a decoded one (FRM) */
enum { STRM_DESC_SZ = 0x1c8, STRM_MEM = 0x20, STRM_W = 0x30, STRM_H = 0x34, STRM_LEN = 0x40, STRM_PTS = 0x1c0 };
enum { FRM_DESC_SZ = 0x330, FRM_MEM = 0x20, FRM_FMT = 0x28, FRM_PTS = 0x30, FRM_W = 0x38, FRM_H = 0x3c, FRM_STRIDE = 0x40, FRM_LUMA_H = 0x4c,
       FRM_VALID_A = 0x50, FRM_UV_STRIDE = 0x5c, FRM_UV_OFF = 0x60, FRM_UV_H = 0x68, FRM_VALID_B = 0x6c, FRM_PLANES = 0xb0 };
enum { PIXFMT_NV12 = 2, PLANE_VIDEO0 = 4, ACQUIRE_MODE = 6, STRIDE_ALIGN = 256 };

#define U32(p, o) (*(uint32_t *)(void *)((uint8_t *)(p) + (o)))
#define U64(p, o) (*(uint64_t *)(void *)((uint8_t *)(p) + (o)))
#define PTR(p, o) (*(void **)(void *)((uint8_t *)(p) + (o)))

typedef struct { const char *name; void *attach, *detach, *rsv; } hal_dev;
typedef int (*picture_cb)(void *user, void *desc);
typedef int (*error_cb)(void *user, int code);
typedef int (*shown_cb)(void *inst, int8_t plane, void *fb, void *user);

typedef struct __attribute__((packed)) {
    uint32_t codec, one;            /* codec: 0 H.264, 1 H.265 */
    picture_cb strm_empty, frame_start, frame_full;
    error_cb error;
    void *user[4];
    uint8_t pad[0x50 - 72];
} vdec_open_cfg;

typedef struct { void **frames, **strms; uint32_t nframes, nstrm; } vdec_pool;

typedef struct __attribute__((packed)) {
    uint64_t z0, z1;
    vdec_pool *pool;
    uint32_t scale_w, scale_h, stride_align, flag24;
    uint8_t no_reorder, pad29[3];
    uint32_t val2c;
} vdec_start_cfg;

typedef struct __attribute__((packed)) {
    uint8_t enable, glb_alpha_en, pre_blend, pad0;
    uint32_t glb_alpha_val;
    uint8_t alg, order, pad1[2];
    uint32_t pos;
    int32_t hoffset, voffset;
} disp_blend;

typedef struct {
    int (*initialize)(hal_dev *table);
    int (*device_open)(const char *name, void *cfg, void **h);
    int (*device_start)(void *h, void *cfg);
    int (*device_close)(void *h);
    int (*mem_alloc)(void *ion, void **mem, uint32_t size, uint32_t align, uint32_t a5, uint32_t a6);
    int (*mem_map)(void *mem, void **va);
    int (*decstrm)(void *vdec, void *req);
    int (*display_open)(void *dev, void **disp, uint8_t vop);
    int (*display_close)(void *dev, void **disp);
    int (*aquire_plane)(void *disp, uint8_t mode, int8_t *plane);
    int (*release_plane)(void *disp, int8_t plane);
    int (*on_shown)(void *disp, int8_t plane, shown_cb cb, void *user);
    int (*push_frame)(void *disp, int8_t plane, void *fb);
    int (*blending_set)(void *disp, int8_t plane, void *cfg);
} hal;

const hal *hal_load(void);          /* NULL: a library or a function is missing, and stderr says which */

#endif
