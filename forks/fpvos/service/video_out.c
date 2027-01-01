/*
 * video_out.c — Goggles 3 VC8000D hardware HEVC/H.264 decode (in a program of its own, video_dec.h) + zero-copy
 * VIDEO0 plane scan-out + core.display gui_hide lease.
 *
 * Hardware HAL offsets and FIFO drop reclamation follow tinkerglass
 * mods/pcdisplay/bridge/{hwdec.c,dispout.c} (AGPL-3.0-or-later).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "video_out.h"

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#if defined(__linux__)
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#endif
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_enlarge.h"
#include "fpvos_hz.h"
#include "fpvos_lead.h"
#include "fpvos_panel.h"
#include "fpvos_picture.h"
#include "fpvos_sps.h"
#include "panel_blur.h"
#include "panel_out.h"
#include "tg_contract.h"
#include "tg_fpvos_contract.h"
#include "video_dec.h"
#include "video_hal.h"

#define PANEL_W       1920
#define PANEL_H       1080
#define PLANE_VIDEO0  4
#define PLANE_GFX1    6
#define N_OVER_BUFS   3
#define PIXFMT_ARGB8  20015u
#define ACQUIRE_MODE  6
#define N_STRM_BUFS   8
#define N_FRAME_BUFS  12
#define N_WAITING     3  /* pictures that wait for their refresh */
#define N_BIG_BUFS    7  /* enlarged pictures: those, on the panel, the next, one being made, and one to spare */
#define STRM_BUF_SZ   (1u << 20)
#define N_TIMINGS     128 /* two seconds of pictures */
#define N_ARRIVED     16  /* pictures ready between two refreshes */
#define STRIDE_ALIGN  256 /* LCDC VIDEO0 takes NV12 with no other */
/* A strip decoder's buffers, and pictures put together: as many as N_BIG_BUFS, for the same places */
#define N_STRIP_STRM   4
#define N_STRIP_FRAMES 8
#define N_JOINED       7
#define N_BUFS         160 /* of all kinds, with those of an earlier decoder that the display still has */
#define BUF_REST_US    100000u /* a buffer given back may still be on the panel: another decoder does not get it for so long */
#define STRIPS_DEAD    90 /* pictures sent to the strip decoders with none coming out: they do not work */

typedef int (*disp_pop_cb)(void *inst, int8_t plane, void *fb, void *user);

typedef struct __attribute__((packed)) {
    uint8_t  enable;
    uint8_t  glb_alpha_en;
    uint8_t  pre_blend;
    uint8_t  _pad0;
    uint32_t glb_alpha_val;
    uint8_t  alg;
    uint8_t  order;
    uint8_t  _pad1[2];
    uint32_t pos;
    int32_t  hoffset;
    int32_t  voffset;
} disp_blend_t;

static struct {
    int loaded;
    int (*initialize)(hal_dev_t *tbl);
    int (*device_open)(const char *name, void *cfg, void **h);
    int (*device_start)(void *h, void *cfg);
    int (*device_stop)(void *h, void *cfg);
    int (*device_close)(void *h);
    int (*mem_alloc)(void *ion, void **mem, uint32_t size, uint32_t align, uint32_t a5, uint32_t a6);
    int (*mem_map)(void *mem, void **va);
    int (*display_open)(void *dev, void **disp, uint8_t vop);
    int (*display_close)(void *dev, void **disp);
    int (*aquire_plane)(void *disp, uint8_t mode, int8_t *plane);
    int (*release_plane)(void *disp, int8_t plane);
    int (*reg_pop_cb)(void *disp, int8_t plane, disp_pop_cb cb, void *user);
    int (*push_frame)(void *disp, int8_t plane, void *fb);
    int (*blending_set)(void *disp, int8_t plane, void *cfg);
    int (*wait_sync)(void *disp); /* may be missing */
    int (*mem_sync)(void *mem, int dir); /* may be missing */
} H;

_Static_assert(VIDEO_DEC_MAX == 1 + FPVOS_STRIPS_MAX, "one decoder for whole pictures, one for each strip");
static hal_dev_t g_hal_devs[VIDEO_DEC_MAX + 3]; /* the decoders, should they run in this program, ion, display, end */
static void *g_hal_lib;

static int g_decoder_failed; /* why fpvos_video_open() returned NULL */

/* Memory that the decoder and the display can use, with its description. The next decoder gets it again. */
typedef struct {
    void *desc, *va;
    uint32_t size;
    int used;
    uint64_t freed_us;
} video_buf;

/* The decoder of one strip */
typedef struct {
    int open;
    int w, h, stride;
    void *strm[N_STRIP_STRM], *strm_va[N_STRIP_STRM];
    int strm_busy[N_STRIP_STRM];
    void *frame[N_STRIP_FRAMES];
    uint8_t *first; /* its first keyframe, kept until every strip's is here and every decoder is open */
    size_t first_len;
    uint64_t first_pts;
    int first_w, first_h;
    int answered;   /* under mu: a picture or an error has come out */
} strip_dec;

/* The decoded strips of one picture */
typedef struct { void *fb[FPVOS_STRIPS_MAX]; uint64_t pts; unsigned have; } strip_set;

struct fpvos_video_out {
    int hide_fd;
    int leased;         /* the lease was asked for: it is taken again after fpvos_video_lend() */
    int ui_shown;       /* FPVOS_UI_*: what the lease lets the UI show over the picture */
    int keys;           /* FPVOS_KEYS_*: the buttons the lease keeps from the UI. Both under lease_mu */
    int others;         /* FPVOS_OTHERS_*, likewise */
    pthread_mutex_t lease_mu;
    pthread_mutex_t plane_mu; /* around every use of `plane`, and `lent`: another program has it (fpvos_video_lend). Taken before mu */
    int lent;
    void *over[N_OVER_BUFS], *over_va[N_OVER_BUFS];
    int8_t over_plane;  /* -1: no layer */
    int over_next;
    fpvos_ink over_stale[N_OVER_BUFS]; /* where each buffer differs from the picture given last */
    void *disp_dev, *disp, *ion;
    int8_t plane;
    video_dec *dec;     /* the decoders' program */
    atomic_int dec_gone, dec_dead; /* it ended by itself; the decoder for whole pictures did not start */
    atomic_int resizing;           /* it ends because we want it to: size_follow() */
    video_buf buf[N_BUFS]; /* under mu */
    int buf_n;
    int paused, working; /* under mu: nobody takes a picture up; who has one in hand */
    int w, h, stride;
    int show_w, show_h; /* on the panel */
    atomic_int place_due; /* its place there is set with the next picture */
    void *strm[N_STRM_BUFS], *strm_va[N_STRM_BUFS];
    int strm_busy[N_STRM_BUFS];
    void *frame[N_FRAME_BUFS];

    pthread_mutex_t mu;
    pthread_cond_t strm_cv, ret_cv;
    void *ret_q[N_BUFS];
    int ret_n;
    pthread_t ret_thread;
    int ret_started;

    struct { void *fb; uint32_t seq; } held[32];
    struct { uint64_t pts; uint32_t decoder_us, panel_us; } timing[N_TIMINGS]; /* under mu */
    uint32_t timing_head, timing_tail;
    uint32_t ready_n;     /* pictures since the last refresh, and the newest of them. Under mu */
    uint64_t ready_pts, ready_us;

    /* 720 and 864 rows: a thread enlarges the newest picture (fpvos_enlarge.h), the display gets that. Under mu but for `enlarge`. */
    int big;
    int engine, engine_failed, engine_runs; /* it is open; it failed; its thread is there */
    fpvos_enlarge enlarge;
    uint32_t big_limit;   /* bench: the engine "fails" after so many */
    pthread_cond_t big_cv;
    int helpers;          /* threads that run: this one, and the one that waits for refreshes */
    void *todo;           /* decoded, waiting */
    void *big_frame[N_BIG_BUFS];
    int big_busy[N_BIG_BUFS];
    uint32_t big_freed[N_BIG_BUFS], big_frees; /* when each came back, in order of coming back */

    /* softened behind the home screen's panels (video_out_soft.h) */
    pthread_mutex_t soft_mu; /* around opening it, and the video starting anew. Taken before the others */
    int soft;             /* under mu: 1: there is memory for it and a thread, -1: it cannot be done, 0: nobody has asked */
    int soft_busy;        /* under mu: the thread has a picture */
    int stuck, moves;     /* under mu: the engine does not answer; it did so, and small and large pictures may come in turn */
    int panels, weak;     /* asked for; weak: atomic */
    uint64_t draw_since;  /* atomic: the engine is at it, 0: it is not */
    void *small, *half;
    uint8_t *small_va, *half_va;
    int fine_works, small_ways, tries, ahead; /* the thread's own, as the next two; small_ways 1: in one step, 2: in two */
    uint64_t came, gap;   /* the last picture, and from one to the next */

    /* the picture in a box (fpvos_video_slot), as the enlarged ones; under mu */
    int box, slot_on, slot_x, slot_y;
    void *slot_frame[N_BIG_BUFS];
    int slot_busy[N_BIG_BUFS];
    uint32_t slot_freed[N_BIG_BUFS];
    int at_x, at_y;       /* where the layer is */

    /* the panel locked to the camera; under mu but for `panel`, which is the refresh thread's */
    panel_out panel;
    int panel_known, follow, unfollow; /* unfollow: the panel gets its own mode back */
    unsigned follow_fps;  /* what `follow` was asked for, 0: nothing */
    int refreshes;        /* the refresh thread runs */
    int panel_give, panel_given; /* the panel is to have its own mode while the plane is lent; 1: it has, -1: it cannot be set */
    double lead;
    fpvos_panel pace;
    double capture;       /* of the picture before, by the air unit's clock */
    struct { uint64_t pts, us; } captured[N_TIMINGS];
    uint32_t captured_n;
    struct { void *fb; uint64_t pts, ready; double capture; } waiting[N_WAITING]; /* oldest first */
    int waiting_n;

    /* the camera held to the screen (fpvos_lead.h); under mu but for `lead_run` and `lead_said_us`, which are the refresh thread's */
    fpvos_hz camera_hz, screen_hz;
    fpvos_lead_run *lead_run;
    double lead_fastest;  /* 0: the camera is let be */
    int lead_tight;       /* LEAD TIGHT */
    fpvos_lead_arrival arrived[N_ARRIVED];
    unsigned arrived_n;
    uint32_t lead_period, lead_anchor, lead_seq;
    uint64_t lead_said_us;

    /* pictures in strips */
    int codec, started;   /* the decoder for whole pictures: 0 not yet set up, 1 running, -1 failed */
    int strips_n;         /* how many, 0: whole pictures */
    atomic_int strips_failed;
    strip_dec strip[FPVOS_STRIPS_MAX];
    unsigned overlap;
    strip_set coming, complete; /* under mu: being decoded; all there, to be put together */
    void *joined[N_JOINED];
    int joined_busy[N_JOINED];  /* under mu, as is when each came back */
    uint32_t joined_freed[N_JOINED], joined_frees;
    atomic_uint unjoined, joins;
    atomic_int stop;
    atomic_uint decoded, pushed, skipped, errors;
    atomic_uint early;    /* skipped before the display got them */
    atomic_int have_dropped; /* the kernel counts too; its count when we began: */
    atomic_uint dropped;
};

static uint64_t mono_us(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

static int align_up(int v, int a) { return (v + a - 1) & ~(a - 1); }

#if TG_S2DSP_BOARD_N3
/* N3: libduml_vcodec's debug hub asserts when a process other than DJI's opens
 * the decoder (its inotify watch fails). The hub only writes debug dumps, and
 * every caller takes 0 as success, so stand in for it. mod.json exports these
 * names (--export-dynamic-symbol) so they bind before libcodec_debug_hub.so. */
#define HUB_STUB(name) int name(void); int name(void) { return 0; }
HUB_STUB(debug_hub_init)
HUB_STUB(debug_hub_deinit)
HUB_STUB(debug_hub_set_dump_enable)
HUB_STUB(debug_hub_set_dump_disable)
HUB_STUB(debug_hub_dump_debuggerd)
HUB_STUB(debug_hub_dump_frame_buffer)
HUB_STUB(debug_hub_dump_stream_buffer)
#endif

/* `decoders`: how many there are to be, if they run in this program */
static int hal_load_once(int decoders) {
    if (H.loaded) return H.loaded > 0 ? 0 : -1;
    H.loaded = -1;

    void *hh = dlopen("libduml_hal.so", RTLD_NOW | RTLD_GLOBAL);
    void *vc = dlopen("libduml_vcodec.so", RTLD_NOW | RTLD_GLOBAL);
    if (!hh || !vc) {
        fprintf(stderr, "video_out: dlopen failed: %s\n", dlerror());
        return -1;
    }

#define SYM(lib, f, name) do { \
    void *p_ = dlsym((lib), (name)); \
    if (!p_) { fprintf(stderr, "video_out: missing %s\n", (name)); return -1; } \
    memcpy(&H.f, &p_, sizeof p_); \
} while (0)

    SYM(hh, initialize,    "duss_hal_initialize");
    SYM(hh, device_open,   "duss_hal_device_open");
    SYM(hh, device_start,  "duss_hal_device_start");
    SYM(hh, device_stop,   "duss_hal_device_stop");
    SYM(hh, device_close,  "duss_hal_device_close");
    SYM(hh, mem_alloc,     "duss_hal_mem_alloc");
    SYM(hh, mem_map,       "duss_hal_mem_map");
    SYM(hh, display_open,  "duss_hal_display_open");
    SYM(hh, display_close, "duss_hal_display_close");
    SYM(hh, aquire_plane,  "duss_hal_display_aquire_plane");
    SYM(hh, release_plane, "duss_hal_display_release_plane");
    SYM(hh, reg_pop_cb,    "duss_hal_display_register_frame_cycle_callback");
    SYM(hh, push_frame,    "duss_hal_display_push_frame");
    SYM(hh, blending_set,  "duss_hal_display_plane_blending_set");
#undef SYM
    void *tg_ = dlsym(hh, "duss_hal_display_wait_sync_signal");
    memcpy(&H.wait_sync, &tg_, sizeof tg_);
    void *ms = dlsym(hh, "duss_hal_mem_sync");
    memcpy(&H.mem_sync, &ms, sizeof ms);
    if (video_dec_symbols(hh, vc) != 0) {
        fprintf(stderr, "video_out: decoder symbols missing\n");
        return -1;
    }

    void *av = dlsym(vc, "duss_hal_attach_vdec");
    void *dv = dlsym(vc, "duss_hal_detach_vdec");
    void *ai = dlsym(hh, "duss_hal_attach_ion_mem");
    void *di = dlsym(hh, "duss_hal_detach_ion_mem");
    void *ad = dlsym(hh, "duss_hal_attach_disp");
    void *dd = dlsym(hh, "duss_hal_detach_disp");
    if (!ai) ai = dlsym(RTLD_DEFAULT, "duss_hal_attach_ion_mem");
    if (!di) di = dlsym(RTLD_DEFAULT, "duss_hal_detach_ion_mem");
    if (!av || !dv || !ai || !di || !ad || !dd) {
        fprintf(stderr, "video_out: attach/detach HAL symbols missing\n");
        return -1;
    }

    int n = 0;
    for (; video_dec_here() && n < decoders; n++) g_hal_devs[n] = (hal_dev_t){ g_video_dec_names[n], av, dv, NULL };
    g_hal_devs[n++] = (hal_dev_t){ "/dev/ion0",        ai, di, NULL };
    g_hal_devs[n++] = (hal_dev_t){ "/dev/dji_display", ad, dd, NULL };
    g_hal_devs[n] = (hal_dev_t){ NULL, NULL, NULL, NULL };

    if (H.initialize(g_hal_devs) != 0) {
        fprintf(stderr, "video_out: duss_hal_initialize failed\n");
        return -1;
    }
    g_hal_lib = hh;
    H.loaded = 1;
    return 0;
}

#define LEASE_LEN 64

/* Always the same length: core.display may read it at any time. keys=: what it keeps from the UI. */
static void lease_line(char out[LEASE_LEN + 1], int alpha, int keys, int others) {
    static const struct { int code, ok, menu, others; } key[] = {
        { TG_KEY_OK_CODE, 1, 1, 0 },
        { TG_KEY_BACK_CODE, 1, 1, FPVOS_OTHERS_BACK },
        { TG_KEY_UP_CODE, 1, 1, FPVOS_OTHERS_BARS }, /* up: DJI's camera settings, which mean nothing here */
        { TG_KEY_DOWN_CODE, 0, 1, FPVOS_OTHERS_BARS },
        { TG_KEY_LEFT_CODE, 0, 1, 0 },
        { TG_KEY_RIGHT_CODE, 0, 1, FPVOS_OTHERS_BARS },
    };
    int n = snprintf(out, LEASE_LEN, "%d alpha=%03d", (int)getpid(), alpha), some = 0;
    for (size_t i = 0; i < sizeof key / sizeof key[0]; i++)
        if ((keys == FPVOS_KEYS_OK && key[i].ok) || (keys == FPVOS_KEYS_MENU && key[i].menu) || (others & key[i].others))
            n += snprintf(out + n, (size_t)(LEASE_LEN - n), "%s%d", some++ ? "," : " keys=", key[i].code);
    memset(out + n, ' ', (size_t)(LEASE_LEN - n));
    out[LEASE_LEN - 1] = '\n';
    out[LEASE_LEN] = 0;
}

/* lease_mu is held. An open menu hides the UI, which would otherwise draw over it. */
static int lease_write(fpvos_video_out *v, int ui_shown, int keys) {
    char msg[LEASE_LEN + 1];
    /* unseen is an alpha of 1: core.display takes every button from a UI at 0 */
    const int alpha = keys == FPVOS_KEYS_MENU || ui_shown == FPVOS_UI_HIDDEN ? 0 : ui_shown == FPVOS_UI_SHOWN ? 255 : 1;
    lease_line(msg, alpha, keys, v->others);
    if (pwrite(v->hide_fd, msg, LEASE_LEN, 0) != LEASE_LEN) return -1;
    v->ui_shown = ui_shown;
    v->keys = keys;
    return 0;
}

static void hide_paths(char hide_path[256], char ack_path[256]) {
    const char *run_root = getenv("TG_RUN_ROOT");
    if (!run_root || !*run_root) run_root = TG_PATH_RUN;
    snprintf(hide_path, 256, "%s/" TG_FILE_GUI_HIDE, run_root);
    snprintf(ack_path, 256, "%s/" TG_FILE_GUI_HIDDEN, run_root);
}

static void gui_hide_end(int fd);
static int g_early = -1; /* the lease, before there is a video. Under g_early_mu: another thread gives it back when the start hangs */
static pthread_mutex_t g_early_mu = PTHREAD_MUTEX_INITIALIZER;

static int gui_hide_take(const char *hide_path, int others) {
    int fd = open(hide_path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    if (flock(fd, LOCK_EX | LOCK_NB) < 0) {
        close(fd);
        return -1;
    }
    char msg[LEASE_LEN + 1];
    lease_line(msg, 0, FPVOS_KEYS_NONE, others);
    if (ftruncate(fd, 0) == 0) (void)write(fd, msg, LEASE_LEN);
    return fd;
}

static int early_lease(int others) {
    char hide_path[256], ack_path[256], msg[LEASE_LEN + 1];
    hide_paths(hide_path, ack_path);
    if (g_early < 0) return (g_early = gui_hide_take(hide_path, others)) < 0 ? -1 : 0;
    lease_line(msg, 0, FPVOS_KEYS_NONE, others);
    return pwrite(g_early, msg, LEASE_LEN, 0) == LEASE_LEN ? 0 : -1;
}

int fpvos_video_lease(int others) {
    pthread_mutex_lock(&g_early_mu);
    const int r = early_lease(others);
    pthread_mutex_unlock(&g_early_mu);
    return r;
}

static int gui_hide_begin(void) {
    char hide_path[256], ack_path[256];
    hide_paths(hide_path, ack_path);
    pthread_mutex_lock(&g_early_mu);
    if (g_early >= 0) (void)early_lease(0);
    const int fd = g_early >= 0 ? g_early : gui_hide_take(hide_path, 0);
    g_early = -1;
    pthread_mutex_unlock(&g_early_mu);
    if (fd < 0) return -1;
    for (int i = 0; i < 50; i++) {
        if (access(ack_path, F_OK) == 0) return fd;
        usleep(20000);
    }
    unlink(hide_path);
    close(fd);
    return -1;
}

void fpvos_video_show_ui(fpvos_video_out *v, int show) { /* FPVOS_UI_* */
    if (!v) return;
    pthread_mutex_lock(&v->lease_mu);
    if (v->hide_fd < 0) v->ui_shown = show; /* for when the lease is there again */
    else if (v->ui_shown != show) (void)lease_write(v, show, v->keys);
    pthread_mutex_unlock(&v->lease_mu);
}

void fpvos_video_claim_keys(fpvos_video_out *v, int keys) {
    if (!v) return;
    pthread_mutex_lock(&v->lease_mu);
    if (v->hide_fd < 0) v->keys = keys;
    else if (v->keys != keys) (void)lease_write(v, v->ui_shown, keys);
    pthread_mutex_unlock(&v->lease_mu);
}

void fpvos_video_others_keys(fpvos_video_out *v, int others) {
    if (!v) return;
    pthread_mutex_lock(&v->lease_mu);
    if (v->others != others) {
        v->others = others;
        if (v->hide_fd >= 0) (void)lease_write(v, v->ui_shown, v->keys);
    }
    pthread_mutex_unlock(&v->lease_mu);
}

void fpvos_video_lease_end(void) {
    pthread_mutex_lock(&g_early_mu);
    gui_hide_end(g_early);
    g_early = -1;
    pthread_mutex_unlock(&g_early_mu);
}

/* ---- the layer over the video ---- */

/* its buffers are ours to reuse in turn: nothing to take back */
static int on_over_pop(void *inst, int8_t plane, void *fb, void *user) {
    (void)inst; (void)plane; (void)fb; (void)user;
    return 0;
}

int fpvos_video_overlay_open(fpvos_video_out *v) {
    if (!v || !v->ion || v->over_plane >= 0) return -1;
    int8_t plane = PLANE_GFX1;
    if (H.aquire_plane(v->disp, ACQUIRE_MODE, &plane) != 0) return -1;
    disp_blend_t b = { .enable = 1, .glb_alpha_val = 255, .order = 1 }; /* by each pixel's alpha, over VIDEO0, under the UI */
    if (plane != PLANE_GFX1 || H.blending_set(v->disp, plane, &b) != 0 || H.reg_pop_cb(v->disp, plane, on_over_pop, NULL) != 0)
        goto fail;
    const uint32_t size = PANEL_W * PANEL_H * 4;
    for (int i = 0; i < N_OVER_BUFS; i++) {
        void *f = calloc(1, FRM_DESC_SZ);
        if (!f || H.mem_alloc(v->ion, (void **)((uint8_t *)f + FRM_MEM), size, 0x80, 0, 0) != 0 ||
            H.mem_map(PTR(f, FRM_MEM), &v->over_va[i]) != 0 || !v->over_va[i]) {
            free(f);
            goto fail;
        }
        U32(f, FRM_FMT) = PIXFMT_ARGB8;
        U32(f, FRM_W) = PANEL_W;
        U32(f, FRM_H) = PANEL_H;
        U32(f, FRM_STRIDE) = PANEL_W * 4;
        U32(f, FRM_LUMA_H) = PANEL_H;
        U32(f, FRM_VALID_A) = size;
        U32(f, FRM_PLANES) = 1u;
        v->over[i] = f;
        fpvos_ink_full(&v->over_stale[i]);
    }
    v->over_plane = plane;
    return 0;
fail: /* what was allocated goes with the process */
    (void)H.release_plane(v->disp, plane);
    return -1;
}

static int overlay_push(fpvos_video_out *v, const uint32_t *argb, const fpvos_ink *dirty) {
    _Static_assert(PANEL_W == FPVOS_INK_W && PANEL_H == FPVOS_INK_H, "fpvos_layers.h is for another screen");
    if (!v || v->over_plane < 0) return -1;
    /* in turn: at a few pictures a second, or 30 of the panels moving, the one before last is long off the panel */
    const int i = v->over_next;
    v->over_next = (i + 1) % N_OVER_BUFS;
    for (int k = 0; k < N_OVER_BUFS; k++) {
        if (dirty) fpvos_ink_or(&v->over_stale[k], dirty);
        else fpvos_ink_full(&v->over_stale[k]);
    }
    fpvos_ink_copy(v->over_va[i], argb, &v->over_stale[i]);
    fpvos_ink_reset(&v->over_stale[i]);
    if (H.mem_sync && H.mem_sync(PTR(v->over[i], FRM_MEM), 1) != 0) return -1;
    return H.push_frame(v->disp, v->over_plane, v->over[i]) == 0 ? 0 : -1;
}

int fpvos_video_overlay_show(fpvos_video_out *v, const uint32_t *argb) { return overlay_push(v, argb, NULL); }

int fpvos_video_overlay_show_dirty(fpvos_video_out *v, const uint32_t *argb, const fpvos_ink *dirty) {
    return overlay_push(v, argb, dirty);
}

static void gui_hide_end(int fd) {
    if (fd < 0) return;
    char hide_path[256], ack_path[256];
    hide_paths(hide_path, ack_path);
    unlink(hide_path);
    close(fd);
    for (int i = 0; i < 25 && access(ack_path, F_OK) == 0; i++) usleep(20000);
}

static void queue_frame_return(fpvos_video_out *v, void *fb) {
    pthread_mutex_lock(&v->mu);
    if (v->ret_n < (int)(sizeof v->ret_q / sizeof v->ret_q[0])) v->ret_q[v->ret_n++] = fb;
    pthread_cond_signal(&v->ret_cv);
    pthread_mutex_unlock(&v->mu);
}

/* The display does not need it any more */
static void release_shown(fpvos_video_out *v, void *fb) {
    for (int i = 0; i < N_BIG_BUFS; i++) {
        if (__atomic_load_n(&v->big_frame[i], __ATOMIC_ACQUIRE) != fb) continue;
        pthread_mutex_lock(&v->mu);
        v->big_busy[i] = 0;
        v->big_freed[i] = ++v->big_frees;
        pthread_cond_broadcast(&v->big_cv);
        pthread_mutex_unlock(&v->mu);
        return;
    }
    for (int i = 0; v->box && i < N_BIG_BUFS; i++) {
        if (v->slot_frame[i] != fb) continue;
        pthread_mutex_lock(&v->mu);
        v->slot_busy[i] = 0;
        v->slot_freed[i] = ++v->big_frees;
        pthread_cond_broadcast(&v->big_cv);
        pthread_mutex_unlock(&v->mu);
        return;
    }
    for (int i = 0; v->strips_n && i < N_JOINED; i++) {
        if (v->joined[i] != fb) continue;
        pthread_mutex_lock(&v->mu);
        v->joined_busy[i] = 0;
        v->joined_freed[i] = ++v->joined_frees;
        pthread_cond_broadcast(&v->big_cv);
        pthread_mutex_unlock(&v->mu);
        return;
    }
    queue_frame_return(v, fb);
}

/* mu is held */
static void buf_give(fpvos_video_out *v, const void *desc) {
    for (int i = 0; desc && i < v->buf_n; i++) {
        if (v->buf[i].desc != desc || !v->buf[i].used) continue;
        v->buf[i].used = 0;
        v->buf[i].freed_us = mono_us();
    }
}

/* To the decoder it is from, or if that has been replaced, to the free buffers */
static int give_frame_to_vdec(fpvos_video_out *v, void *fb) {
    int which = -1, idx = 0;
    pthread_mutex_lock(&v->mu);
    for (int i = 0; i < N_FRAME_BUFS; i++)
        if (v->frame[i] == fb) which = 0, idx = i;
    for (int k = 0; k < FPVOS_STRIPS_MAX; k++)
        for (int i = 0; i < N_STRIP_FRAMES; i++)
            if (v->strip[k].frame[i] == fb) which = 1 + k, idx = i;
    if (which < 0) buf_give(v, fb);
    pthread_mutex_unlock(&v->mu);
    return which < 0 || atomic_load(&v->dec_gone) ? 0 : video_dec_give(v->dec, which, idx);
}

/* mu is held: whoever set `working` is done with the picture it had */
static void work_done(fpvos_video_out *v) {
    if (--v->working == 0 && v->paused) pthread_cond_broadcast(&v->big_cv);
}

static void *return_worker(void *arg) {
    fpvos_video_out *v = arg;
    pthread_mutex_lock(&v->mu);
    for (;;) {
        while ((v->ret_n == 0 || v->paused) && !atomic_load(&v->stop)) pthread_cond_wait(&v->ret_cv, &v->mu);
        if (atomic_load(&v->stop)) break; /* the decoder goes as well */
        void *fb = v->ret_q[--v->ret_n];
        v->working++;
        pthread_mutex_unlock(&v->mu);
        if (give_frame_to_vdec(v, fb) != 0) atomic_fetch_add(&v->errors, 1);
        pthread_mutex_lock(&v->mu);
        work_done(v);
    }
    pthread_mutex_unlock(&v->mu);
    return NULL;
}

/* Under mu: the panel begins a refresh at `now`, with the newest picture that is ready. The older ones are never seen.
 * (When the display gives a picture back says nothing: skipped ones come back as well, and in no fixed order.) */
static void note_refresh(fpvos_video_out *v, uint64_t now) {
    fpvos_hz_add(&v->screen_hz, (double)now, (double)now);
    const uint32_t n = v->ready_n;
    v->ready_n = 0u;
    if (n == 0u) return;
    atomic_fetch_add(&v->skipped, n - 1u);
    if (v->timing_head - v->timing_tail >= N_TIMINGS) return;
    const uint32_t k = v->timing_head++ % N_TIMINGS;
    v->timing[k].pts = v->ready_pts;
    v->timing[k].decoder_us = (uint32_t)(v->ready_us - v->ready_pts);
    v->timing[k].panel_us = now > v->ready_us ? (uint32_t)(now - v->ready_us) : 0u;
}

/* The kernel's own count of pictures it dropped on the plane, since it started. 0: cannot tell, as before the first picture */
static int kernel_dropped(uint32_t *dropped) {
    FILE *f = fopen("/proc/display/plane", "r"); /* VOP 0, then plane 4, come first */
    if (!f) return 0;
    char line[160];
    int have = 0;
    while (!have && fgets(line, sizeof line, f) && !strstr(line, "plane 5")) {
        const char *p = strstr(line, "frame total drop: ");
        if (p) have = sscanf(p, "frame total drop: %u", dropped) == 1;
    }
    fclose(f);
    return have;
}

static int on_disp_pop(void *inst, int8_t plane, void *fb, void *user) {
    (void)inst; (void)plane;
    fpvos_video_out *v = user;
    if (!fb) return 0;

    void *rel[32];
    int nrel = 0;
    pthread_mutex_lock(&v->mu);
    int me = -1;
    for (int i = 0; i < 32; i++) {
        if (v->held[i].fb == fb) { me = i; break; }
    }
    if (me >= 0) {
        uint32_t seq = v->held[me].seq;
        /* Per-VOP FIFO: reclaim older frames, should the display drop one without a callback. */
        for (int i = 0; i < 32; i++) {
            if (!v->held[i].fb) continue;
            if (i != me && (int32_t)(v->held[i].seq - seq) >= 0) continue;
            rel[nrel++] = v->held[i].fb;
            v->held[i].fb = NULL;
        }
    }
    v->working++;
    pthread_mutex_unlock(&v->mu);

    for (int i = 0; i < nrel; i++) release_shown(v, rel[i]);
    pthread_mutex_lock(&v->mu);
    work_done(v);
    pthread_mutex_unlock(&v->mu);
    return 0;
}

static void never_shown(fpvos_video_out *v, void *fb);
static int place(fpvos_video_out *v, int w, int h);
static int place_at(fpvos_video_out *v, int x, int y);

/* Before a picture goes to the display: the layer where this kind of picture belongs */
static void move_layer(fpvos_video_out *v, const void *fb) {
    int x = -1, y = -1;
    pthread_mutex_lock(&v->mu);
    for (int i = 0; i < N_BIG_BUFS; i++)
        if (v->slot_frame[i] == fb) x = v->slot_x, y = v->slot_y;
    pthread_mutex_unlock(&v->mu);
    if (x < 0) {
        const int w = (int)U32(fb, FRM_W), h = (int)U32(fb, FRM_H);
        x = w < PANEL_W ? ((PANEL_W - w) / 2) & ~1 : 0;
        y = h < PANEL_H ? ((PANEL_H - h) / 2) & ~1 : 0;
    }
    if (x != v->at_x || y != v->at_y) (void)place_at(v, x, y);
}

/* Hands a picture that is ready since `now` to the display */
static void show_picture(fpvos_video_out *v, void *desc, uint64_t pts, uint64_t now) {
    pthread_mutex_lock(&v->plane_mu);
    if (v->lent) {
        pthread_mutex_unlock(&v->plane_mu);
        never_shown(v, desc);
        return;
    }
    pthread_mutex_lock(&v->mu);
    int slot = -1;
    for (int i = 0; i < 32; i++) {
        if (!v->held[i].fb) { slot = i; break; }
    }
    uint32_t seq = atomic_fetch_add(&v->pushed, 1);
    if (slot >= 0) {
        v->held[slot].fb = desc;
        v->held[slot].seq = seq;
        v->ready_n++;
        v->ready_pts = pts;
        v->ready_us = now;
    }
    for (int i = 0; !v->follow && v->lead_fastest > 0.0 && v->arrived_n < N_ARRIVED && i < N_TIMINGS; i++) {
        if (!v->captured[i].us || v->captured[i].pts != pts) continue;
        v->arrived[v->arrived_n++] = (fpvos_lead_arrival){ .t_us = now, .cap_us = v->captured[i].us };
        v->captured[i].us = 0u;
        break;
    }
    pthread_mutex_unlock(&v->mu);

    if (v->box || __atomic_load_n(&v->moves, __ATOMIC_RELAXED)) move_layer(v, desc);
    else if (atomic_exchange(&v->place_due, 0)) (void)place(v, v->show_w, v->show_h);
    if (slot < 0 || H.push_frame(v->disp, v->plane, desc) != 0) {
        if (slot >= 0) {
            pthread_mutex_lock(&v->mu);
            v->held[slot].fb = NULL;
            pthread_mutex_unlock(&v->mu);
        }
        atomic_fetch_add(&v->errors, 1);
        release_shown(v, desc);
    }
    pthread_mutex_unlock(&v->plane_mu);
}

/* It came too late, or too early after the one before */
static void never_shown(fpvos_video_out *v, void *fb) {
    atomic_fetch_add(&v->pushed, 1);
    atomic_fetch_add(&v->early, 1);
    release_shown(v, fb);
}

/* ---- the panel locked to the camera (fpvos_panel.h) ---- */
#define PUSH_LEAD_US 500.0 /* a picture is handed over this long before its refresh */

static void sleep_until(double t) {
    const struct timespec ts = { .tv_sec = (time_t)(t / 1e6), .tv_nsec = (long)(fmod(t, 1e6) * 1e3) };
    while (t > 0.0 && clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &ts, NULL) == EINTR) { }
}

/* The newest of the pictures whose time has come goes out, for the refresh at `refresh`; without a lock the newest of all */
static void show_due(fpvos_video_out *v, double refresh) {
    void *old[N_WAITING], *fb = NULL;
    uint64_t pts = 0u, ready = 0u;
    int n = 0, k = 0;
    pthread_mutex_lock(&v->mu);
    if (v->paused) {
        pthread_mutex_unlock(&v->mu);
        return;
    }
    v->working++;
    while (k < v->waiting_n && (!v->pace.locked || fpvos_panel_due(&v->pace, v->waiting[k].capture, refresh))) {
        if (fb) old[n++] = fb;
        fb = v->waiting[k].fb;
        pts = v->waiting[k].pts;
        ready = v->waiting[k++].ready;
    }
    v->waiting_n -= k;
    memmove(v->waiting, v->waiting + k, (size_t)v->waiting_n * sizeof v->waiting[0]);
    pthread_mutex_unlock(&v->mu);
    for (int i = 0; i < n; i++) never_shown(v, old[i]);
    if (fb) show_picture(v, fb, pts, ready);
    pthread_mutex_lock(&v->mu);
    work_done(v);
    pthread_mutex_unlock(&v->mu);
}

/* A picture is ready: to the display, or if the panel is locked, to those that wait for their refresh */
static void picture_ready(fpvos_video_out *v, void *fb, uint64_t pts, uint64_t now) {
    void *old = NULL;
    int waits = 0;
    pthread_mutex_lock(&v->mu);
    if (v->follow) {
        double capture = v->capture + v->pace.nominal; /* unless the air unit says */
        for (int i = 0; i < N_TIMINGS; i++) {
            if (!v->captured[i].us || v->captured[i].pts != pts) continue;
            capture = (double)v->captured[i].us;
            v->captured[i].us = 0u;
            fpvos_panel_picture(&v->pace, capture, (double)now);
            break;
        }
        v->capture = capture;
        waits = v->pace.locked;
        if (waits) {
            if (v->waiting_n == N_WAITING) {
                old = v->waiting[0].fb;
                memmove(v->waiting, v->waiting + 1, (N_WAITING - 1) * sizeof v->waiting[0]);
                v->waiting_n--;
            }
            v->waiting[v->waiting_n].fb = fb;
            v->waiting[v->waiting_n].pts = pts;
            v->waiting[v->waiting_n].ready = now;
            v->waiting[v->waiting_n++].capture = capture;
        }
    }
    pthread_mutex_unlock(&v->mu);
    if (old) never_shown(v, old);
    if (!waits) show_picture(v, fb, pts, now);
}

/* Returns 0 if the panel is not to be locked any more */
static int lock_panel(fpvos_video_out *v) {
    pthread_mutex_lock(&v->mu);
    const fpvos_panel p = v->pace;
    pthread_mutex_unlock(&v->mu);
    if (!p.want) return 1;
    double refresh = 0.0;
    const double t0 = (double)mono_us();
    const int ok = panel_out_align(&v->panel, p.h, p.v, p.at, &refresh) == 0;
    pthread_mutex_lock(&v->mu);
    if (ok) fpvos_panel_done(&v->pace, refresh, (double)mono_us());
    pthread_mutex_unlock(&v->mu);
    if (ok) printf("panel: locked to the camera: %.3f Hz, %d x %d, it was dark for %.0f ms%s", 1e6 / fpvos_panel_period(p.h, p.v), p.h, p.v,
                   ((double)mono_us() - t0) / 1e3, p.locked ? "" : "\n");
    if (ok && p.locked) printf("; pictures had waited %.1f ms too long\n", p.off / 1e3);
    fflush(stdout);
    return ok;
}

static int unlock_panel(fpvos_video_out *v, const char *why) {
    pthread_mutex_lock(&v->mu);
    v->follow = 0;
    v->follow_fps = 0u;
    v->pace.locked = v->pace.want = 0;
    pthread_mutex_unlock(&v->mu);
    show_due(v, 0.0);
    if (why) printf("panel: %s, not locked any more\n", why);
    fflush(stdout);
    return panel_out_restore(&v->panel);
}

/* The refresh thread's part of panel_give(): what was followed is remembered for later */
static void hand_over_panel(fpvos_video_out *v) {
    pthread_mutex_lock(&v->mu);
    const unsigned fps = v->follow_fps;
    const int due = v->panel_give && !v->panel_given;
    pthread_mutex_unlock(&v->mu);
    if (!due) return;
    const int r = unlock_panel(v, fps ? "another program gets the screen" : NULL);
    pthread_mutex_lock(&v->mu);
    if (v->panel_give) v->panel_given = r == 0 ? 1 : -1;
    v->follow_fps = fps;
    pthread_cond_broadcast(&v->big_cv);
    pthread_mutex_unlock(&v->mu);
}

/* At a refresh: what the screen asks of the camera */
static void lead_step(fpvos_video_out *v, uint64_t vb) {
    fpvos_lead_run *r = v->lead_run;
    if (!r) return;
    fpvos_lead_arrival in[N_ARRIVED];
    pthread_mutex_lock(&v->mu);
    const unsigned n = v->arrived_n;
    memcpy(in, v->arrived, n * sizeof in[0]);
    v->arrived_n = 0u;
    const double fastest = v->follow || v->panel_give ? 0.0 : v->lead_fastest;
    r->tight = v->lead_tight;
    const double screen = fpvos_hz_over(&v->screen_hz) >= 2.0 ? fpvos_hz_of(&v->screen_hz) : 0.0;
    /* by the air unit's own clock: the first pictures come late after a pause, and by ours that reads as another rate for seconds */
    const double camera_us = fpvos_hz_over(&v->camera_hz) >= 2.0 ? v->camera_hz.period : 0.0;
    pthread_mutex_unlock(&v->mu);
    const int was_running = r->running, was_held = r->running && r->lead.held;
    if (fpvos_lead_vblank(r, vb, in, n, screen > 0.0 ? 1e6 / screen : 0.0, camera_us, fastest)) {
        pthread_mutex_lock(&v->mu);
        v->lead_period = r->period_q8, v->lead_anchor = r->anchor, v->lead_seq = r->seq;
        pthread_mutex_unlock(&v->mu);
    }
    const int held = r->running && r->lead.held;
    if (r->running != was_running)
        printf("lead: %s\n", r->running ? "on: the air unit's camera is to follow the screen's refresh" : r->why);
    if (held != was_held) printf("lead: %s\n", held ? "the camera is in step" : "the camera is out of step");
    if (r->running && r->lead.have && vb - v->lead_said_us >= 5000000u) {
        v->lead_said_us = vb;
        printf("lead: expected wait %.2f ms, %.1f%% too late (%u pictures), the camera %+.0f us from its grid, "
               "frame %.3f us on its clock\n", r->lead.wait_us / 1e3, r->lead.late * 100.0, (unsigned)r->lead.n,
               r->lead.follow_err, r->lead.T);
    }
    if (r->running != was_running || held != was_held) fflush(stdout);
}

/* Waits for each refresh: notes which picture it shows, and hands over the next one in time if the panel is locked */
static void *refresh_worker(void *arg) {
    fpvos_video_out *v = arg;
    int bad = 0, astray = 0;
    uint64_t looked = 0u;
#if defined(__linux__)
    (void)prctl(PR_SET_TIMERSLACK, 1000ul); /* ns; this thread only */
    (void)setpriority(PRIO_PROCESS, (id_t)syscall(SYS_gettid), -15);
#endif
    while (!atomic_load(&v->stop) && bad < 100) {
        hand_over_panel(v);
        pthread_mutex_lock(&v->mu);
        const int follow = v->follow, off = v->unfollow && !follow;
        v->unfollow = 0;
        pthread_mutex_unlock(&v->mu);
        if (off) (void)unlock_panel(v, "the video starts anew at another rate");
        if (follow && !lock_panel(v)) (void)unlock_panel(v, "it cannot be set");
        if (H.wait_sync(v->disp) != 0) {
            if (++bad == 20 && follow) (void)unlock_panel(v, "it does not say when it refreshes");
            usleep(10000);
            continue;
        }
        bad = 0;
        const uint64_t now = mono_us();
        pthread_mutex_lock(&v->mu);
        note_refresh(v, now);
        if (v->follow) fpvos_panel_refresh(&v->pace, (double)now);
        const int locked = v->pace.locked;
        const double next = locked ? fpvos_panel_next(&v->pace, (double)now + v->lead + 100.0) : 0.0;
        pthread_mutex_unlock(&v->mu);
        lead_step(v, now);
        uint32_t dropped;
        if (!atomic_load(&v->have_dropped) && atomic_load(&v->pushed) && kernel_dropped(&dropped)) {
            atomic_store(&v->dropped, dropped);
            atomic_store(&v->have_dropped, 1);
        }
        if (now - looked > 1000000u) {
            looked = now;
            pthread_mutex_lock(&v->mu);
            const int again = fpvos_panel_astray(&v->pace);
            pthread_mutex_unlock(&v->mu);
            astray = again ? astray + 1 : 0;
            if (again) {
                printf("panel: it does not refresh at the rate it was set to\n");
                panel_out_again(&v->panel);
            }
            if (follow && !panel_out_is_ours(&v->panel)) (void)unlock_panel(v, "another program has set it");
            else if (astray > 3) (void)unlock_panel(v, "it cannot be set");
        }
        if (locked) sleep_until(next - v->lead);
        show_due(v, next);
    }
    (void)unlock_panel(v, NULL);
    pthread_mutex_lock(&v->mu);
    v->helpers--;
    v->refreshes = 0;
    pthread_cond_broadcast(&v->big_cv);
    pthread_mutex_unlock(&v->mu);
    return NULL;
}

int fpvos_video_follow(fpvos_video_out *v, unsigned fps) {
    if (!v || !v->panel_known) return -1;
    const char *lead = getenv("FPVOS_PANEL_LEAD"), *part = getenv("FPVOS_PANEL_PART"); /* bench: us; 0..1 */
    pthread_mutex_lock(&v->mu);
    v->lead = lead ? strtod(lead, NULL) : PUSH_LEAD_US;
    if (v->panel_give) { /* once the screen is ours again */
        fpvos_panel can;
        const int no = fpvos_panel_init(&can, fps, v->lead);
        v->follow_fps = no ? 0u : fps;
        pthread_mutex_unlock(&v->mu);
        return no;
    }
    const int r = fpvos_panel_init(&v->pace, fps, v->lead);
    if (part) v->pace.part = strtod(part, NULL);
    if (r != 0 && v->follow) v->unfollow = 1; /* the refresh thread's to do */
    v->follow = r == 0;
    v->follow_fps = r == 0 ? fps : 0u;
    pthread_mutex_unlock(&v->mu);
    return r;
}

void fpvos_video_lead_camera(fpvos_video_out *v, double fastest_hz, int tight) {
    if (!v) return;
    pthread_mutex_lock(&v->mu);
    v->lead_fastest = fastest_hz;
    v->lead_tight = tight;
    pthread_mutex_unlock(&v->mu);
}

uint32_t fpvos_video_lead(fpvos_video_out *v, uint32_t *period_q8, uint32_t *anchor) {
    *period_q8 = *anchor = 0u;
    if (!v) return 0u;
    pthread_mutex_lock(&v->mu);
    *period_q8 = v->lead_period, *anchor = v->lead_anchor;
    const uint32_t seq = v->lead_seq;
    pthread_mutex_unlock(&v->mu);
    return seq;
}

void fpvos_video_rates(fpvos_video_out *v, double *camera_hz, double *camera_s, double *screen_hz, double *screen_s) {
    *camera_hz = *camera_s = *screen_hz = *screen_s = 0.0;
    if (!v) return;
    pthread_mutex_lock(&v->mu);
    *camera_hz = fpvos_hz_of(&v->camera_hz), *camera_s = fpvos_hz_over(&v->camera_hz);
    *screen_hz = fpvos_hz_of(&v->screen_hz), *screen_s = fpvos_hz_over(&v->screen_hz);
    pthread_mutex_unlock(&v->mu);
}

void fpvos_video_captured(fpvos_video_out *v, uint64_t pts_us, uint64_t capture_us) {
    if (!v) return;
    pthread_mutex_lock(&v->mu);
    fpvos_hz_add(&v->camera_hz, (double)capture_us, (double)pts_us);
    const uint32_t i = v->captured_n++ % N_TIMINGS;
    v->captured[i].pts = pts_us;
    v->captured[i].us = capture_us;
    pthread_mutex_unlock(&v->mu);
}

int fpvos_video_panel_reset(void) {
    void *dev = NULL, *disp = NULL;
    uint32_t zero = 0;
    if (hal_load_once(1) < 0 || H.device_open("/dev/dji_display", &zero, &dev) != 0 || H.display_open(dev, &disp, 0) != 0) return 1;
    const int r = panel_out_reset(g_hal_lib, disp);
    (void)H.display_close(dev, &disp);
    (void)H.device_close(dev);
    return r ? 1 : 0;
}

static int place_at(fpvos_video_out *v, int x, int y) {
    disp_blend_t b = {
        .enable = 1,
        .glb_alpha_en = 1,
        .glb_alpha_val = 255,
        .alg = 0,
        .order = 0,
        .pos = 0,
        .hoffset = x,
        .voffset = y,
    };
    v->at_x = x, v->at_y = y;
    if (v->lent) return 0; /* fpvos_video_take() does it */
    return H.blending_set(v->disp, v->plane, &b);
}

/* Where on the panel a picture of this size goes: the middle */
static int place(fpvos_video_out *v, int w, int h) {
    return place_at(v, w < PANEL_W ? ((PANEL_W - w) / 2) & ~1 : 0, h < PANEL_H ? ((PANEL_H - h) / 2) & ~1 : 0);
}

int fpvos_video_slot(fpvos_video_out *v, int on, int x, int y) {
    if (!v || !v->box) return 0;
    pthread_mutex_lock(&v->mu);
    v->slot_on = on, v->slot_x = x, v->slot_y = y;
    const int can = v->engine && !v->engine_failed;
    pthread_mutex_unlock(&v->mu);
    return can;
}

static void strips_fail(fpvos_video_out *v, const char *why) {
    if (!atomic_exchange(&v->strips_failed, 1)) fprintf(stderr, "video_out: strips: %s\n", why);
}

/* The strips of one picture, stacked: each without the rows it shares with its neighbours. 0: done */
static int compose(fpvos_video_out *v, void *to, const strip_set *set) {
    int y = 0;
    for (int k = 0; k < v->strips_n; k++) {
        const int top = k ? (int)v->overlap : 0, bottom = k + 1 < v->strips_n ? (int)v->overlap : 0, rows = v->strip[k].h - top - bottom;
        if (rows <= 0 || y + rows > v->h) return -1;
        const int r = fpvos_enlarge_rows(&v->enlarge, to, set->fb[k], v->w, top, rows, y);
        if (r) return r;
        y += rows;
    }
    return y == v->h ? 0 : -1;
}

/* mu is held, and released while it works: a complete set of strips becomes the picture that is next */
static void join_strips(fpvos_video_out *v) {
    if (!v->complete.have) return;
    int j = -1; /* the longest free: one that only just came back may still be on the panel, and writing into it would tear the picture */
    for (int i = 0; i < N_JOINED; i++)
        if (!v->joined_busy[i] && (j < 0 || v->joined_freed[i] < v->joined_freed[j])) j = i;
    if (j < 0) return;
    const strip_set set = v->complete;
    v->complete.have = 0u;
    v->joined_busy[j] = 1;
    pthread_mutex_unlock(&v->mu);
    void *to = v->joined[j], *old = NULL;
    const int r = atomic_load(&v->stop) ? -1 : compose(v, to, &set);
    for (int k = 0; k < v->strips_n; k++) queue_frame_return(v, set.fb[k]);
    if (r) {
        if (!atomic_load(&v->stop)) strips_fail(v, "the 2D engine does not put them together");
        release_shown(v, to);
        pthread_mutex_lock(&v->mu);
        return;
    }
    U64(to, FRM_PTS) = set.pts;
    atomic_store(&v->unjoined, 0u);
    atomic_fetch_add(&v->joins, 1u);
    atomic_fetch_add(&v->decoded, 1u);
    pthread_mutex_lock(&v->mu);
    old = v->todo;
    v->todo = to;
    if (!old) return;
    pthread_mutex_unlock(&v->mu);
    never_shown(v, old);
    pthread_mutex_lock(&v->mu);
}

#include "video_out_soft.h"

/* Puts strips together, enlarges and softens, whichever of them is wanted */
static void *enlarge_worker(void *arg) {
    fpvos_video_out *v = arg;
    pthread_mutex_lock(&v->mu);
    while (!atomic_load(&v->stop)) {
        if (v->paused) {
            pthread_cond_wait(&v->big_cv, &v->mu);
            continue;
        }
        v->working++;
        join_strips(v);
        work_done(v);
        if (v->paused) continue;
        const int slot = v->box && v->slot_on && !v->engine_failed, big = !slot && v->big && !v->engine_failed, large = big || slot;
        const int soft = v->soft > 0 && !slot && !v->engine_failed && soft_fits(v) && __atomic_load_n(&PB.live, __ATOMIC_ACQUIRE);
        int b = -1;
        /* The longest free: one that only just came back may still be on the panel, and writing into it tears the picture */
        int *busy = slot ? v->slot_busy : v->big_busy;
        const uint32_t *freed = slot ? v->slot_freed : v->big_freed;
        void **to = slot ? v->slot_frame : v->big_frame;
        for (int i = 0; v->todo && (large || soft) && i < N_BIG_BUFS; i++)
            if (to[i] && !busy[i] && (b < 0 || freed[i] < freed[b])) b = i;
        if (!v->todo || (large && b < 0)) {
            pthread_cond_wait(&v->big_cv, &v->mu);
            continue;
        }
        void *from = v->todo;
        v->todo = NULL;
        if (b >= 0) busy[b] = 1;
        v->working++;
        v->soft_busy = 1;
        pthread_mutex_unlock(&v->mu);
        const uint64_t pts = U64(from, FRM_PTS), t0 = mono_us();
        const int panel = soft_begin(v, soft, t0), draws = b >= 0 && (large || (panel && PB.now));
        int failed = 0;
        if (draws) {
            const int w = slot ? FPVOS_SLOT_W : v->show_w, h = slot ? FPVOS_SLOT_H : v->show_h;
            __atomic_store_n(&v->draw_since, t0, __ATOMIC_RELAXED);
            if (!large) failed = fpvos_enlarge_draw(&v->enlarge, to[b], from, w, h);
            else failed = v->enlarge.n == v->big_limit ? -1 : fpvos_enlarge_scaled(&v->enlarge, to[b], from, w, h);
            __atomic_store_n(&v->draw_since, 0u, __ATOMIC_RELAXED);
            if (!large) pb_cost((uint32_t)(mono_us() - t0));
            if (!failed && panel && PB.now) soft_rows(soft_va(v, to[b]), align_up(PANEL_W, STRIDE_ALIGN));
        }
        if (atomic_load(&v->stop)) { /* the display may be closed */
            pthread_mutex_lock(&v->mu);
            work_done(v);
            break;
        }
        pthread_mutex_lock(&v->mu);
        const int drops = soft_drops(v, soft, large, failed);
        pthread_mutex_unlock(&v->mu);
        if (b >= 0 && (drops || failed || !draws)) {
            if (!drops && failed && large) { /* as it is, in the middle */
                fprintf(stderr, "video_out: the 2D engine fails (%d), the picture stays small\n", failed);
                pthread_mutex_lock(&v->plane_mu);
                (void)place(v, v->w, v->h);
                pthread_mutex_unlock(&v->plane_mu);
            }
            release_shown(v, to[b]);
        }
        if (drops) {
            never_shown(v, from);
        } else {
            const int copied = draws && !failed;
            if (copied && !panel) release_shown(v, from);
            picture_ready(v, copied ? to[b] : from, pts, mono_us());
            soft_end(v, panel && !failed, copied, from, t0);
            if (copied && panel) release_shown(v, from);
        }
        pthread_mutex_lock(&v->mu);
        if (failed && large && !drops) v->engine_failed = 1;
        v->soft_busy = v->stuck = 0;
        work_done(v);
    }
    v->helpers--;
    pthread_cond_broadcast(&v->big_cv);
    pthread_mutex_unlock(&v->mu);
    return NULL;
}

static void whole_frame(fpvos_video_out *v, void *desc) {
    const uint64_t now = mono_us();
    const int whole = U32(desc, FRM_VALID_A) != 0 && U32(desc, FRM_VALID_B) != 0;
    if ((!whole && U64(desc, FRM_PTS) == 0) || atomic_load(&v->stop)) { /* an empty buffer coming back */
        queue_frame_return(v, desc);
        return;
    }
    if (whole) {
        atomic_fetch_add(&v->decoded, 1);
    } else {
        /* A picture with damage: the decoder leaves the plane sizes out. Show it all the same, the
         * stream repairs itself by intra refresh and has no regular keyframes to wait for. */
        U32(desc, FRM_VALID_A) = (uint32_t)(v->stride * v->h);
        U32(desc, FRM_VALID_B) = (uint32_t)(v->stride * v->h / 2);
    }

    pthread_mutex_lock(&v->mu);
    const int boxed = v->box && v->slot_on && !v->engine_failed, past = soft_stuck(v, now) || (!v->big && !boxed && !soft_wants(v));
    void *old = v->todo; /* the display would skip it as well */
    if (past) {
        if (v->soft) v->todo = NULL;
        else old = NULL;
        pthread_mutex_unlock(&v->mu);
        if (old) never_shown(v, old);
        picture_ready(v, desc, U64(desc, FRM_PTS), now);
        return;
    }
    v->todo = desc;
    pthread_cond_broadcast(&v->big_cv);
    pthread_mutex_unlock(&v->mu);
    if (old) never_shown(v, old);
}

/* Memory of `size` bytes with a blank description: a free one of the smallest that will do, or a new one. NULL: none. The library's own release
 * of such memory is not used: untried. */
static void *buf_take(fpvos_video_out *v, uint32_t size, void **va) {
    const uint64_t now = mono_us();
    void *desc = NULL;
    pthread_mutex_lock(&v->mu);
    int b = -1;
    for (int i = 0; i < v->buf_n; i++)
        if (!v->buf[i].used && v->buf[i].size >= size && now - v->buf[i].freed_us >= BUF_REST_US && (b < 0 || v->buf[i].size < v->buf[b].size)) b = i;
    if (b < 0 && v->buf_n < N_BUFS) {
        void *f = calloc(1, FRM_DESC_SZ), *at = NULL;
        if (f && H.mem_alloc(v->ion, (void **)((uint8_t *)f + FRM_MEM), size, 0x80, 0, 0) == 0 && H.mem_map(PTR(f, FRM_MEM), &at) == 0 && at) {
            b = v->buf_n++;
            v->buf[b] = (video_buf){ .desc = f, .va = at, .size = size };
        } else {
            free(f);
        }
    }
    if (b >= 0) {
        v->buf[b].used = 1;
        desc = v->buf[b].desc;
        if (va) *va = v->buf[b].va;
        void *mem = PTR(desc, FRM_MEM);
        memset(desc, 0, FRM_DESC_SZ);
        PTR(desc, FRM_MEM) = mem;
    } else {
        fprintf(stderr, "video_out: no memory for a buffer of %u bytes, with %d there\n", size, v->buf_n);
    }
    pthread_mutex_unlock(&v->mu);
    return desc;
}

/* An NV12 picture's description for the HAL, with memory of `size` bytes */
static void *make_frame(fpvos_video_out *v, int w, int h, int stride, uint32_t size) {
    void *f = buf_take(v, size, NULL);
    if (f) hal_frame_describe(f, w, h, stride);
    return f;
}

/* The same for a picture that is written by us and shown: without the decoder's additions */
static void *make_shown(fpvos_video_out *v, int w, int h) {
    const int stride = align_up(w, STRIDE_ALIGN);
    void *f = make_frame(v, w, h, stride, (uint32_t)align_up(stride * h * 3 / 2, (int)sysconf(_SC_PAGESIZE)));
    if (!f) return NULL;
    U32(f, FRM_VALID_A) = (uint32_t)(stride * h);
    U32(f, FRM_VALID_B) = (uint32_t)(stride * h / 2);
    return f;
}

static int start_helper(fpvos_video_out *v, void *(*run)(void *)) {
    pthread_t t;
    pthread_mutex_lock(&v->mu);
    const int r = pthread_create(&t, NULL, run, v);
    if (r == 0) {
        v->helpers++;
        (void)pthread_detach(t);
    }
    pthread_mutex_unlock(&v->mu);
    return r;
}

_Static_assert(STRM_MEM == FRM_MEM && STRM_DESC_SZ <= FRM_DESC_SZ, "one kind of buffer for both");

/* Decoder `which` with its input buffers and its pictures of width x height. 0: it runs */
static int decoder_run(fpvos_video_out *v, int which, int codec, void **strm, void **strm_va, int nstrm, void **frame, int nframes, int width, int height, int stride) {
    const int pg = (int)sysconf(_SC_PAGESIZE);
    const uint32_t fsize = (uint32_t)align_up((stride * align_up(height, 16) * 3) / 2 + pg, pg);
    for (int i = 0; i < nstrm; i++) {
        if (!(strm[i] = buf_take(v, STRM_BUF_SZ, &strm_va[i]))) return -1;
        U32(strm[i], STRM_W) = (uint32_t)width;
        U32(strm[i], STRM_H) = (uint32_t)height;
    }
    for (int i = 0; i < nframes; i++)
        if (!(frame[i] = make_frame(v, width, height, stride, fsize))) return -1;
    return video_dec_open(v->dec, which, codec == FPVOS_CODEC_HEVC, width, height, stride, frame, nframes, strm, nstrm);
}

/* The decoder for whole pictures */
static int decoder_start(fpvos_video_out *v) {
    v->stride = align_up(align_up(v->w, 16), STRIDE_ALIGN);
    return decoder_run(v, 0, v->codec, v->strm, v->strm_va, N_STRM_BUFS, v->frame, N_FRAME_BUFS, v->w, v->h, v->stride);
}

/* ---- pictures in strips ---- */

/* The strips of a picture are collected; with the last one it goes to the worker. A newer picture's strip ends the wait. */
static void strip_frame(fpvos_video_out *v, int k, void *desc) {
    strip_dec *d = &v->strip[k];
    const int whole = U32(desc, FRM_VALID_A) != 0 && U32(desc, FRM_VALID_B) != 0;
    const uint64_t pts = U64(desc, FRM_PTS);
    pthread_mutex_lock(&v->mu);
    d->answered = 1;
    pthread_cond_broadcast(&v->strm_cv);
    pthread_mutex_unlock(&v->mu);
    if ((!whole && pts == 0) || atomic_load(&v->stop)) {
        queue_frame_return(v, desc);
        return;
    }
    if (!whole) {
        U32(desc, FRM_VALID_A) = (uint32_t)(d->stride * d->h);
        U32(desc, FRM_VALID_B) = (uint32_t)(d->stride * d->h / 2);
    }
    void *back[2 * FPVOS_STRIPS_MAX];
    int n = 0;
    pthread_mutex_lock(&v->mu);
    if (pts < v->coming.pts) {
        back[n++] = desc;
    } else {
        if (pts > v->coming.pts) {
            for (int i = 0; i < FPVOS_STRIPS_MAX; i++)
                if (v->coming.have >> i & 1u) back[n++] = v->coming.fb[i];
            v->coming.have = 0u;
            v->coming.pts = pts;
        }
        if (v->coming.have >> k & 1u) back[n++] = v->coming.fb[k];
        v->coming.fb[k] = desc;
        v->coming.have |= 1u << k;
        if (v->coming.have == (1u << v->strips_n) - 1u) {
            for (int i = 0; i < FPVOS_STRIPS_MAX; i++)
                if (v->complete.have >> i & 1u) back[n++] = v->complete.fb[i];
            v->complete = v->coming;
            v->coming.have = 0u;
            pthread_cond_broadcast(&v->big_cv);
        }
    }
    pthread_mutex_unlock(&v->mu);
    for (int i = 0; i < n; i++) queue_frame_return(v, back[i]);
}

/* ---- from the decoders (video_dec.h) ---- */

static void on_empty(void *user, int which, int idx) {
    fpvos_video_out *v = user;
    pthread_mutex_lock(&v->mu);
    if (which == 0) v->strm_busy[idx] = 0;
    else v->strip[which - 1].strm_busy[idx] = 0;
    pthread_cond_broadcast(&v->strm_cv);
    pthread_mutex_unlock(&v->mu);
}

static void on_frame(void *user, int which, int idx) {
    fpvos_video_out *v = user;
    if (which == 0) whole_frame(v, v->frame[idx]);
    else strip_frame(v, which - 1, v->strip[which - 1].frame[idx]);
}

static void on_error(void *user, int which) {
    fpvos_video_out *v = user;
    atomic_fetch_add(&v->errors, 1);
    if (which == 0) return;
    pthread_mutex_lock(&v->mu);
    v->strip[which - 1].answered = 1;
    pthread_cond_broadcast(&v->strm_cv);
    pthread_mutex_unlock(&v->mu);
}

static void on_gone(void *user) {
    fpvos_video_out *v = user;
    if (!atomic_load(&v->stop)) fprintf(stderr, "video_out: the decoder's program ended by itself\n");
    pthread_mutex_lock(&v->mu);
    atomic_store(&v->dec_gone, 1);
    pthread_cond_broadcast(&v->strm_cv);
    pthread_mutex_unlock(&v->mu);
}

static const video_dec_calls g_dec_calls = { on_empty, on_frame, on_error, on_gone };

static int strip_start(fpvos_video_out *v, int k) {
    strip_dec *d = &v->strip[k];
    d->w = d->first_w;
    d->h = d->first_h;
    d->stride = align_up(align_up(d->w, 16), STRIDE_ALIGN);
    d->open = 1;
    return decoder_run(v, 1 + k, FPVOS_CODEC_HEVC, d->strm, d->strm_va, N_STRIP_STRM, d->frame, N_STRIP_FRAMES, d->w, d->h, d->stride);
}

/* Whether the strips make the picture that everything behind the decoders is set up for */
static int strips_fit(const fpvos_video_out *v) {
    int height = -2 * (int)v->overlap * (v->strips_n - 1);
    for (int k = 0; k < v->strips_n; k++) {
        if (v->strip[k].first_w != v->w) return 0;
        height += v->strip[k].first_h;
    }
    return height == v->h;
}

static int strip_decoders(const fpvos_video_out *v) {
    int n = 0;
    for (int k = 0; k < FPVOS_STRIPS_MAX; k++) n += v->strip[k].open;
    return n;
}

int fpvos_video_strips_failed(const fpvos_video_out *v) { return v ? atomic_load(&v->strips_failed) : 0; }

uint32_t fpvos_video_strips_joined(const fpvos_video_out *v) { return v ? atomic_load(&v->joins) : 0u; }

static struct timespec in_ms(long ms) {
    struct timespec t;
    clock_gettime(CLOCK_REALTIME, &t);
    t.tv_nsec += ms * 1000000L;
    t.tv_sec += t.tv_nsec / 1000000000L;
    t.tv_nsec %= 1000000000L;
    return t;
}

static int strip_feed(fpvos_video_out *v, strip_dec *d, const uint8_t *au, size_t len, uint64_t pts_us) {
    const struct timespec dl = in_ms(200);
    int idx = -1;
    pthread_mutex_lock(&v->mu);
    for (;;) {
        for (int i = 0; i < N_STRIP_STRM && idx < 0; i++)
            if (!d->strm_busy[i]) idx = i;
        if (idx >= 0 || atomic_load(&v->dec_gone) || pthread_cond_timedwait(&v->strm_cv, &v->mu, &dl) != 0) break;
    }
    if (idx >= 0) d->strm_busy[idx] = 1;
    pthread_mutex_unlock(&v->mu);
    if (atomic_load(&v->dec_gone)) return -2; /* not the strips' fault */
    if (idx < 0) {
        strips_fail(v, "a decoder takes nothing more");
        return -2;
    }
    memcpy(d->strm_va[idx], au, len);
    if (video_dec_submit(v->dec, 1 + (int)(d - v->strip), idx, (uint32_t)len, pts_us) == 0) return 0;
    pthread_mutex_lock(&v->mu);
    d->strm_busy[idx] = 0;
    pthread_mutex_unlock(&v->mu);
    atomic_fetch_add(&v->errors, 1);
    return -3;
}

static void strips_forget_first(fpvos_video_out *v) {
    for (int k = 0; k < FPVOS_STRIPS_MAX; k++) {
        free(v->strip[k].first);
        v->strip[k].first = NULL;
    }
}

/* Every strip's first keyframe is here. All the decoders are opened with none of them decoding, then each decodes its first picture alone; from
 * the next picture on they run side by side. */
static int strips_open(fpvos_video_out *v) {
    if (!strips_fit(v)) {
        strips_fail(v, "they do not make the picture that was asked for");
        return -4;
    }
    for (int k = 0; k < v->strips_n; k++)
        if (strip_start(v, k) != 0) {
            if (!atomic_load(&v->dec_gone)) strips_fail(v, "no decoder for one of them");
            return -4;
        }
    for (int k = 0; k < v->strips_n; k++) {
        strip_dec *d = &v->strip[k];
        const int r = strip_feed(v, d, d->first, d->first_len, d->first_pts);
        if (r != 0) return r;
        const struct timespec dl = in_ms(100);
        pthread_mutex_lock(&v->mu);
        while (!d->answered && !atomic_load(&v->dec_gone) && pthread_cond_timedwait(&v->strm_cv, &v->mu, &dl) == 0) { }
        const int answered = d->answered;
        pthread_mutex_unlock(&v->mu);
        if (!answered) printf("video_out: strip %d: no first picture within 100 ms\n", k);
    }
    strips_forget_first(v);
    atomic_fetch_add(&v->unjoined, 1u);
    printf("video_out: %d strips of a %dx%d picture, %u rows shared at each join: their decoders run\n", v->strips_n, v->w, v->h, v->overlap);
    fflush(stdout);
    return 0;
}

int fpvos_video_submit_strip(fpvos_video_out *v, unsigned k, unsigned overlap, const uint8_t *au, size_t len, uint64_t pts_us) {
    if (!v || !au || len == 0u || len > STRM_BUF_SZ || (int)k >= v->strips_n || v->started || atomic_load(&v->strips_failed)) return -1;
    strip_dec *d = &v->strip[k];
    if (!d->open) { /* its size is in the first keyframe */
        int w = 0, h = 0;
        if (!fpvos_hevc_size(au, len, &w, &h)) return 0;
        uint8_t *copy = malloc(len);
        if (!copy) return -1;
        memcpy(copy, au, len);
        free(d->first);
        d->first = copy, d->first_len = len, d->first_pts = pts_us;
        d->first_w = w, d->first_h = h;
        v->overlap = overlap;
        for (int j = 0; j < v->strips_n; j++) /* of one picture, or what follows would not fit the older ones */
            if (!v->strip[j].first || v->strip[j].first_pts != pts_us) return 0;
        for (int j = 0; j < v->strips_n; j++) printf("video_out: strip %d is %dx%d\n", j, v->strip[j].first_w, v->strip[j].first_h);
        fflush(stdout); /* should a decoder take the goggles with it */
        return strips_open(v);
    }
    const int r = strip_feed(v, d, au, len, pts_us);
    if (r == 0 && (int)k == v->strips_n - 1 && atomic_fetch_add(&v->unjoined, 1u) >= STRIPS_DEAD) strips_fail(v, "no picture comes out of the decoders");
    return r;
}

static int g_picture = 100, g_box; /* for the decoders opened from now on */

void fpvos_video_picture_size(int percent) { g_picture = percent; }

void fpvos_video_with_box(int wanted) { g_box = wanted; }

/* What pictures of v->w x v->h, whole or in strips, become on the panel, and the 2D engine for that */
static void output_size(fpvos_video_out *v) {
    const int big_w = fpvos_enlarge_width(v->w, v->h);
    const int smaller = g_picture < 100;
    v->box = g_box;
    if ((big_w || v->strips_n || smaller || v->box) && v->big_limit && !v->engine)
        v->engine = fpvos_enlarge_open(&v->enlarge, g_hal_lib, big_w) == 0;
    v->enlarge.width = (uint32_t)big_w;
    const int works = v->engine && !v->engine_failed;
    v->big = (big_w || smaller) && works;
    if (v->strips_n && !works) strips_fail(v, "there is no 2D engine to put them together");
    v->show_w = v->w, v->show_h = v->h;
    if (v->big)
        fpvos_picture_dims(big_w ? big_w : v->w, big_w ? FPVOS_ENLARGE_TO_H : v->h, g_picture, &v->show_w, &v->show_h);
}

/* The pictures that the 2D engine makes, and its thread */
static int output_start(fpvos_video_out *v) {
    if (v->soft > 0 && !v->big && soft_fits(v) && soft_buffers(v) != 0) {
        pthread_mutex_lock(&v->mu);
        soft_ends(v, "no memory", -1);
        pthread_mutex_unlock(&v->mu);
    }
    for (int i = 0; v->big && i < N_BIG_BUFS; i++)
        if (!(v->big_frame[i] = make_shown(v, v->show_w, v->show_h))) return -1;
    for (int i = 0; v->strips_n && i < N_JOINED; i++)
        if (!(v->joined[i] = make_shown(v, v->w, v->h))) return -1;
    for (int i = 0; v->box && v->engine && i < N_BIG_BUFS; i++)
        if (!(v->slot_frame[i] = make_shown(v, FPVOS_SLOT_W, FPVOS_SLOT_H))) return -1;
    if ((v->big || v->strips_n || (v->box && v->engine)) && !v->engine_runs) {
        if (start_helper(v, enlarge_worker) != 0) return -1;
        v->engine_runs = 1;
    }
    return 0;
}

fpvos_video_out *fpvos_video_open(int codec, int width, int height, int hide_gui, int strips) {
    g_decoder_failed = 0;
    if (strips < 2 || strips > FPVOS_STRIPS_MAX) strips = 0;
    if (width <= 0 || height <= 0 || hal_load_once(1 + strips) < 0) return NULL;
    fpvos_video_out *v = calloc(1, sizeof *v);
    if (!v) return NULL;

    v->hide_fd = -1;
    v->over_plane = -1;
    pthread_mutex_init(&v->lease_mu, NULL);
    pthread_mutex_init(&v->plane_mu, NULL);
    pthread_mutex_init(&v->soft_mu, NULL);
    v->panel.guard = -1;
    v->plane = PLANE_VIDEO0;
    v->w = width;
    v->h = height;
    v->codec = codec;
    v->strips_n = strips;
    v->started = !strips;
    v->lead_run = calloc(1, sizeof *v->lead_run); /* NULL: the camera is let be */
    pthread_mutex_init(&v->mu, NULL);
    pthread_cond_init(&v->strm_cv, NULL);
    pthread_cond_init(&v->ret_cv, NULL);
    pthread_cond_init(&v->big_cv, NULL);
    atomic_init(&v->stop, 0);
    const char *limit = getenv("FPVOS_ENLARGE"); /* bench: so many pictures, then as if the engine failed; 0: none */
    v->big_limit = limit ? (uint32_t)strtoul(limit, NULL, 0) : UINT32_MAX;
    output_size(v);

    if (hide_gui) {
        v->hide_fd = gui_hide_begin();
        if (v->hide_fd < 0) {
            fprintf(stderr, "video_out: core.display gui_hide lease unavailable\n");
            goto fail;
        }
        v->leased = 1;
    }

    uint32_t zero = 0;
    if (H.device_open("/dev/dji_display", &zero, &v->disp_dev) != 0 ||
        H.display_open(v->disp_dev, &v->disp, 0) != 0 ||
        H.aquire_plane(v->disp, ACQUIRE_MODE, &v->plane) != 0) {
        fprintf(stderr, "video_out: cannot acquire VIDEO0 plane\n");
        goto fail;
    }

    if (place(v, v->show_w, v->show_h) != 0 ||
        H.reg_pop_cb(v->disp, v->plane, on_disp_pop, v) != 0) {
        fprintf(stderr, "video_out: VIDEO0 blending/callback setup failed\n");
        goto fail;
    }

    v->panel_known = !TG_S2DSP_BOARD_N3 && /* the N3 panel runs at 60 Hz, not 100 */
        panel_out_open(&v->panel, g_hal_lib, v->disp) == 0;

    if (H.device_open("/dev/ion0", &zero, &v->ion) != 0 ||
        H.device_start(v->ion, &zero) != 0) {
        fprintf(stderr, "video_out: /dev/ion0 open/start failed\n");
        goto fail;
    }

    v->dec = video_dec_start(&g_dec_calls, v, 1 + strips);
    if (!v->dec || (!strips && decoder_start(v) != 0)) { /* (with strips: at the first whole picture, if none come) */
        g_decoder_failed = 1;
        goto fail;
    }
    if (pthread_create(&v->ret_thread, NULL, return_worker, v) != 0) goto fail;
    v->ret_started = 1;
    if (output_start(v) != 0) goto fail;
    if (H.wait_sync) {
        v->refreshes = 1;
        if (start_helper(v, refresh_worker) != 0) v->refreshes = 0;
    }
    return v;

fail:
    fpvos_video_close(v);
    return NULL;
}

#define SIZE_WITHIN 4096u /* a keyframe begins with what says its size */

/* The stream has another size than we were told, or than before: the decoder starts anew for that, with this picture. 0: it can go on */
static int size_follow(fpvos_video_out *v, const uint8_t *au, size_t len) {
    int w = 0, h = 0;
    if (v->codec != FPVOS_CODEC_HEVC || v->strips_n || !v->dec || atomic_load(&v->dec_gone) || atomic_load(&v->dec_dead) || video_dec_here()) return 0;
    if (!fpvos_hevc_size(au, len < SIZE_WITHIN ? len : SIZE_WITHIN, &w, &h) || (w == v->w && h == v->h)) return 0;
    if (w * 9 != h * 16 && w * 3 != h * 4) return 0; /* no camera's: damage */
    printf("video_out: the pictures are %dx%d, not %dx%d\n", w, h, v->w, v->h);
    atomic_store(&v->resizing, 1);
    const int r = fpvos_video_again(v, v->codec, w, h, 0);
    if (r != 0) atomic_store(&v->dec_dead, 1); /* whoever feeds us sees to it */
    atomic_store(&v->resizing, 0);
    return r;
}

int fpvos_video_submit_au(fpvos_video_out *v, const uint8_t *au, size_t len, uint64_t pts_us) {
    if (!v || !au || len == 0u || len > STRM_BUF_SZ) return -1;
    if (size_follow(v, au, len) != 0) return -4;
    if (!v->started) { /* strips were wanted, and none came, or the video has started anew */
        v->started = strip_decoders(v) == 0 && !atomic_load(&v->dec_gone) && decoder_start(v) == 0 ? 1 : -1;
        if (v->started < 0 && v->strips_n) strips_fail(v, "no decoder for whole pictures after them");
        else if (v->started < 0) atomic_store(&v->dec_dead, 1);
    }
    if (v->started < 0) return -4;

    struct timespec dl;
    clock_gettime(CLOCK_REALTIME, &dl);
    dl.tv_nsec += 200 * 1000000L;
    if (dl.tv_nsec >= 1000000000L) { dl.tv_sec++; dl.tv_nsec -= 1000000000L; }

    pthread_mutex_lock(&v->mu);
    int idx = -1;
    for (;;) {
        for (int i = 0; i < N_STRM_BUFS; i++) {
            if (!v->strm_busy[i]) { idx = i; break; }
        }
        if (idx >= 0 || atomic_load(&v->dec_gone)) break;
        if (pthread_cond_timedwait(&v->strm_cv, &v->mu, &dl) != 0) break;
    }
    if (idx >= 0) v->strm_busy[idx] = 1;
    pthread_mutex_unlock(&v->mu);
    if (idx < 0) return -2;

    memcpy(v->strm_va[idx], au, len);
    if (video_dec_submit(v->dec, 0, idx, (uint32_t)len, pts_us) != 0) {
        pthread_mutex_lock(&v->mu);
        v->strm_busy[idx] = 0;
        pthread_mutex_unlock(&v->mu);
        atomic_fetch_add(&v->errors, 1);
        return -3;
    }
    return 0;
}

int fpvos_video_open_failed_decoder(void) { return g_decoder_failed; }

int fpvos_video_decoder_failed(const fpvos_video_out *v) { return v && (atomic_load(&v->dec_gone) || atomic_load(&v->dec_dead)) && !atomic_load(&v->resizing); }

/* mu is held: the old decoder's or worker's buffers. What the display has comes to give_frame_to_vdec() later on. */
static void retire(fpvos_video_out *v, void **desc, int n) {
    for (int i = 0; i < n; i++) {
        int shown = 0;
        for (int k = 0; k < 32; k++) shown |= v->held[k].fb == desc[i];
        if (!shown) buf_give(v, desc[i]);
        desc[i] = NULL;
    }
}

static int start_anew(fpvos_video_out *v, int codec, int width, int height, int strips) {
    if (strips < 2 || strips > FPVOS_STRIPS_MAX) strips = 0;
    const uint64_t t0 = mono_us();
    const struct timespec dl = in_ms(1000);
    pthread_mutex_lock(&v->mu);
    v->paused = 1;
    pthread_cond_broadcast(&v->big_cv);
    while (v->working && pthread_cond_timedwait(&v->big_cv, &v->mu, &dl) == 0) { }
    const int hangs = v->working;
    pthread_mutex_unlock(&v->mu);
    if (hangs) {
        fprintf(stderr, "video_out: the 2D engine or the display does not answer\n");
        return -1;
    }
    if (video_dec_stop(v->dec) != 0) return -1; /* it still has the buffers, and a second one must not start beside it */
    v->dec = NULL; /* no callback from here on */
    atomic_store(&v->dec_gone, 1);
    const uint64_t t1 = mono_us();

    pthread_mutex_lock(&v->mu);
    while (v->working) pthread_cond_wait(&v->big_cv, &v->mu); /* the display giving a picture back: moments */
    v->todo = NULL;
    memset(&v->coming, 0, sizeof v->coming);
    memset(&v->complete, 0, sizeof v->complete);
    atomic_fetch_add(&v->pushed, (unsigned)v->waiting_n); /* never shown */
    atomic_fetch_add(&v->early, (unsigned)v->waiting_n);
    v->waiting_n = 0;
    for (int i = 0; i < v->ret_n; i++) buf_give(v, v->ret_q[i]);
    v->ret_n = 0;
    retire(v, v->frame, N_FRAME_BUFS);
    retire(v, v->strm, N_STRM_BUFS);
    retire(v, v->joined, N_JOINED);
    retire(v, v->big_frame, N_BIG_BUFS);
    retire(v, v->slot_frame, N_BIG_BUFS);
    memset(v->slot_busy, 0, sizeof v->slot_busy);
    memset(v->strm_busy, 0, sizeof v->strm_busy);
    memset(v->joined_busy, 0, sizeof v->joined_busy);
    memset(v->big_busy, 0, sizeof v->big_busy);
    for (int k = 0; k < FPVOS_STRIPS_MAX; k++) {
        strip_dec *d = &v->strip[k];
        retire(v, d->frame, N_STRIP_FRAMES);
        retire(v, d->strm, N_STRIP_STRM);
        free(d->first);
        memset(d, 0, sizeof *d);
    }
    memset(&v->camera_hz, 0, sizeof v->camera_hz); /* it may be set to another rate */
    pthread_mutex_unlock(&v->mu);

    v->w = width, v->h = height;
    v->codec = codec;
    v->strips_n = strips;
    v->started = 0; /* the decoder opens with the first picture */
    atomic_store(&v->strips_failed, 0);
    atomic_store(&v->unjoined, 0u);
    atomic_store(&v->joins, 0u);
    atomic_store(&v->dec_dead, 0);
    atomic_store(&v->dec_gone, 0);
    v->dec = video_dec_start(&g_dec_calls, v, 1 + strips);
    if (!v->dec) {
        atomic_store(&v->dec_gone, 1);
        return -1;
    }
    /* Its program gets ready meanwhile: until then the buffers have rested, and are used again */
    const uint64_t rested = mono_us() - t1;
    if (rested < BUF_REST_US + 1000u) usleep((useconds_t)(BUF_REST_US + 1000u - rested));
    output_size(v);
    atomic_store(&v->place_due, 1); /* the last picture is still shown, and stays where it is */
    if (output_start(v) != 0) return -1;
    pthread_mutex_lock(&v->mu);
    v->paused = 0;
    pthread_cond_broadcast(&v->big_cv);
    pthread_cond_broadcast(&v->ret_cv);
    pthread_mutex_unlock(&v->mu);
    printf("video_out: the decoder's program anew: %.1f ms to end it, %.1f ms in all, %d buffers\n", (double)(t1 - t0) / 1e3,
           (double)(mono_us() - t0) / 1e3, v->buf_n);
    fflush(stdout);
    return 0;
}

int fpvos_video_again(fpvos_video_out *v, int codec, int width, int height, int strips) {
    if (!v || !v->dec || video_dec_here()) return -1;
    pthread_mutex_lock(&v->soft_mu); /* no panel gets its pictures ready meanwhile */
    const int r = start_anew(v, codec, width, height, strips);
    pthread_mutex_unlock(&v->soft_mu);
    return r;
}

void fpvos_video_close(fpvos_video_out *v) {
    if (!v) return;
    atomic_store(&v->stop, 1);
    pthread_mutex_lock(&v->mu);
    pthread_cond_broadcast(&v->ret_cv);
    pthread_cond_broadcast(&v->strm_cv);
    pthread_cond_broadcast(&v->big_cv);
    struct timespec dl;
    clock_gettime(CLOCK_REALTIME, &dl);
    dl.tv_sec += 3; /* should the 2D engine or the panel hang: the radio must be given back all the same */
    while (v->helpers && pthread_cond_timedwait(&v->big_cv, &v->mu, &dl) == 0) { }
    const int hangs = v->helpers;
    pthread_mutex_unlock(&v->mu);
    if (v->ret_started) pthread_join(v->ret_thread, NULL);
    const int stays = video_dec_stop(v->dec) != 0; /* before the display closes: no picture comes any more */
    if (hangs) fprintf(stderr, "video_out: the 2D engine or the panel does not answer\n");
    else if (v->enlarge.n)
        printf("video_out: %u pictures enlarged: %.2f ms on average, %.2f at worst\n", v->enlarge.n, (double)v->enlarge.us_sum / v->enlarge.n / 1e3, v->enlarge.us_worst / 1e3);

    if (!hangs && v->panels) pb_stop();

    if (v->disp) {
        if (v->over_plane >= 0) (void)H.release_plane(v->disp, v->over_plane);
        if (!v->lent) (void)H.release_plane(v->disp, v->plane);
        (void)H.display_close(v->disp_dev, &v->disp);
    }
    if (v->disp_dev) (void)H.device_close(v->disp_dev);
    gui_hide_end(v->hide_fd);
    strips_forget_first(v);
    /* Decoders in this program are not closed (same as pcdisplay): its end takes them back. Until then their threads call back into `v`, which
     * must stay. */
    if (stays || hangs) return;
    pthread_cond_destroy(&v->ret_cv);
    pthread_cond_destroy(&v->strm_cv);
    pthread_cond_destroy(&v->big_cv);
    pthread_mutex_destroy(&v->mu);
    pthread_mutex_destroy(&v->lease_mu);
    pthread_mutex_destroy(&v->plane_mu);
    pthread_mutex_destroy(&v->soft_mu);
    free(v->lead_run);
    free(v);
}

#include "video_out_lend.h"

void fpvos_video_stats(const fpvos_video_out *v, uint32_t *decoded,
                       uint32_t *pushed, uint32_t *skipped, uint32_t *errors) {
    if (!v) return;
    if (decoded) *decoded = atomic_load(&v->decoded);
    if (pushed) *pushed = atomic_load(&v->pushed);
    uint32_t dropped;
    if (skipped) *skipped = atomic_load(&v->skipped) + atomic_load(&v->early); /* too few: a picture ready just before a refresh misses it as well */
    if (skipped && v->have_dropped && kernel_dropped(&dropped)) *skipped = dropped - atomic_load(&v->dropped) + atomic_load(&v->early);
    if (errors) *errors = atomic_load(&v->errors);
}

int fpvos_video_timing(fpvos_video_out *v, uint64_t *pts_us, uint32_t *decoder_us, uint32_t *panel_us) {
    if (!v) return 0;
    pthread_mutex_lock(&v->mu);
    const int have = v->timing_tail != v->timing_head;
    if (have) {
        const uint32_t k = v->timing_tail++ % N_TIMINGS;
        *pts_us = v->timing[k].pts;
        *decoder_us = v->timing[k].decoder_us;
        *panel_us = v->timing[k].panel_us;
    }
    pthread_mutex_unlock(&v->mu);
    return have;
}
