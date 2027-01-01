/*
 * fpvos_view.c — Goggles 3 host service & bench CLI for fpvOS on Sparrow2 DSP.
 *
 * Subcommands:
 *   session     What the menu starts: link to the air unit until another aircraft is chosen (fpvos_session.c)
 *   replay FILE Bench-test VC8000D H.265 decode + VIDEO0 scanout with an Annex-B .h265 or
 *               fpvOS 0x80-framed record file (--width=W --height=H --fps=N --raw-hevc)
 *   stock       Restore DJI's stock O4 radio firmware (resets Sparrow2 + restarts dji_sdrs_agent)
 *   join        Link to a paired air unit: uplink replies, live video, OSD (fpvos_join.c)
 *   look        Listen whether the paired air unit is on (fpvos_look.c)
 *   tx-cal      Measure the transmit timing (fpvos_cmd_txcal.c)
 *   tx-safe     Zero-emission TX calibration audit, power solver, and PA-OFF IQMC/LO cal (fpvos_tx_cal.c)
 *   osd-test    Made-up OSD in DJI's overlay, without the radio
 *   self-test   Verify MAC, WiMAX LDPC, air command, and rhythm tracker on device
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _DEFAULT_SOURCE
#include <errno.h>
#include <math.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "ar8030_burst.h"
#include "ar8030_dsp_rx.h"
#include "ar8030_osd.h"
#include "ar8030_phy.h"
#include "ar8030_stream.h"
#include "ar8030_tx.h"
#include "fpvos_osd_link.h"
#include "fpvos_probe.h"
#include "fpvos_session.h"
#include "fpvos_tx_cal.h"
#include "fpvos_view_internal.h"
#include "open8030_mac.h"
#include "../preload/fpvos_paths.h"
#include "s2_loader.h"
#include "tg_contract.h"
#include "tg_fpvos_contract.h"
#include "fpvos_left_behind.h"
#include "video_dec.h"
#include "video_out.h"
#include "panel_out.h"

volatile sig_atomic_t g_stop = 0;

static unsigned g_end_by; /* a session's receiver */
static void on_signal(int sig) {
    if (sig == SIGTERM) fpvos_end_by(g_end_by);
    g_stop = 1;
}

static uint64_t mono_us(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000u + (uint64_t)ts.tv_nsec / 1000u;
}

typedef struct {
    fpvos_video_out *vout;
    uint32_t frame_us;
    uint64_t next_pts;
    uint32_t submitted;
} replay_ctx;

static void on_replay_au(const uint8_t *annexb, size_t len, int is_key, void *vctx) {
    (void)is_key;
    replay_ctx *rc = vctx;
    if (g_stop) return;
    if (fpvos_video_submit_au(rc->vout, annexb, len, rc->next_pts) == 0) {
        rc->submitted++;
        rc->next_pts += rc->frame_us;
        usleep(rc->frame_us);
    }
}

static int cmd_replay(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: fpvos_view replay <file> [--width=1280] [--height=720] [--fps=60] [--raw-hevc]\n");
        return 2;
    }
    const char *path = argv[2];
    int w = 1280, h = 720, fps = 60, raw_hevc = 0;
    for (int i = 3; i < argc; i++) {
        if (!strncmp(argv[i], "--width=", 8)) w = atoi(argv[i] + 8);
        else if (!strncmp(argv[i], "--height=", 9)) h = atoi(argv[i] + 9);
        else if (!strncmp(argv[i], "--fps=", 6)) fps = atoi(argv[i] + 6);
        else if (!strcmp(argv[i], "--raw-hevc")) raw_hevc = 1;
    }
    if (fps < 1) fps = 60;

    FILE *f = fopen(path, "rb");
    if (!f) {
        fprintf(stderr, "fpvos_view: cannot open %s: %s\n", path, strerror(errno));
        return 1;
    }
    fseek(f, 0, SEEK_END);
    long fsz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (fsz <= 0 || fsz > (16L << 20)) {
        fclose(f);
        fprintf(stderr, "fpvos_view: invalid file size %ld\n", fsz);
        return 1;
    }
    uint8_t *data = malloc((size_t)fsz);
    if (!data || fread(data, 1, (size_t)fsz, f) != (size_t)fsz) {
        free(data);
        fclose(f);
        fprintf(stderr, "fpvos_view: read failed\n");
        return 1;
    }
    fclose(f);

    fpvos_video_out *vout = fpvos_video_open(FPVOS_CODEC_HEVC, w, h, 1, 1);
    if (!vout) {
        free(data);
        fprintf(stderr, "fpvos_view: VC8000D / VIDEO0 unavailable\n");
        return 1;
    }

    replay_ctx rc = { .vout = vout, .frame_us = (uint32_t)(1000000 / fps), .next_pts = mono_us(), .submitted = 0 };
    fprintf(stderr, "fpvos_view: replaying %s (%ld B, %dx%d @ %d fps, %s)\n",
            path, fsz, w, h, fps, raw_hevc ? "raw-hevc" : "0x80-records");

    if (raw_hevc) {
        while (!g_stop) {
            if (fpvos_video_submit_au(vout, data, (size_t)fsz, rc.next_pts) != 0) break;
            rc.submitted++;
            rc.next_pts += rc.frame_us;
            usleep(rc.frame_us);
        }
    } else {
        ar8030_video_stream vs;
        ar8030_stream_init(&vs, on_replay_au, NULL, &rc);
        for (size_t off = 0; off < (size_t)fsz && !g_stop; off += 4096u) {
            size_t chunk = ((size_t)fsz - off < 4096u) ? ((size_t)fsz - off) : 4096u;
            ar8030_stream_push(&vs, data + off, chunk);
        }
        ar8030_stream_free(&vs);
    }

    uint32_t dec = 0, pushed = 0, recl = 0, errs = 0;
    fpvos_video_stats(vout, &dec, &pushed, &recl, &errs);
    fprintf(stderr, "fpvos_view: replay done (submitted=%u decoded=%u pushed=%u reclaimed=%u errors=%u)\n",
            rc.submitted, dec, pushed, recl, errs);

    fpvos_video_close(vout);
    free(data);
    return 0;
}

static int cmd_self_test(void) {
    static const uint8_t k_expected[24] = {
        0x58, 0x00, 0xcd, 0xd6, 0x00, 0x00, 0x10, 0x00,
        0x10, 0x00, 0xa0, 0xfc, 0x21, 0x02, 0x40, 0x00,
        0x01, 0x02, 0x03, 0x04, 0x00, 0x00, 0x00, 0x00,
    };
    open8030_dev_report rep = {
        .state = 1,
        .slot = OPEN8030_SLOT_UNASSIGNED,
        .pairing = 0,
        .rx_channel = 2,
        .slot_value = 0,
        .status_bits = 0x40,
        .local_id = { 0x01, 0x02, 0x03, 0x04 },
    };
    uint8_t buf[64];
    int n = open8030_encode_dev_packet(0, &rep, 0, NULL, 0, buf, sizeof buf);
    if (n != (int)sizeof k_expected || memcmp(buf, k_expected, sizeof k_expected) != 0) {
        fprintf(stderr, "fpvos_view: Open8030 DEV vector mismatch\n");
        return 1;
    }
    open8030_mac_packet pkt;
    if (open8030_mac_parse(buf, (size_t)n, &pkt) != 0 || pkt.outband_len != 16) {
        fprintf(stderr, "fpvos_view: Open8030 MAC parse failed\n");
        return 1;
    }

    /* Quick WiMAX LDPC encode/decode sanity check */
    uint8_t info[AR8030_LDPC_K], cw[AR8030_LDPC_N], dec[AR8030_LDPC_N];
    int16_t llr[AR8030_LDPC_N];
    for (int i = 0; i < AR8030_LDPC_K; i++) info[i] = (uint8_t)((i * 37 + 11) & 1);
    ar8030_ldpc_encode_word(info, cw);
    for (int i = 0; i < AR8030_LDPC_N; i++) llr[i] = cw[i] ? (int16_t)-24 : (int16_t)24;
    for (int i = 0; i < 20; i++) llr[i * 97] = (int16_t)(-llr[i * 97] / 3);
    int flips = 0;
    if (ar8030_ldpc_decode_word(llr, NULL, 0, dec, &flips) != 0 ||
        memcmp(dec, cw, sizeof cw) != 0 || flips != 20) {
        fprintf(stderr, "fpvos_view: WiMAX LDPC self-test failed\n");
        return 1;
    }

    uint8_t cmd_buf[32], w_arg = 4;
    if (ar8030_build_air_cmd(1, AR8030_CMD_WIDTH, &w_arg, 1, cmd_buf, sizeof cmd_buf) != 13) {
        fprintf(stderr, "fpvos_view: air command build failed\n");
        return 1;
    }

    /* Quick rhythm tracker + UL DEV frame sanity check */
    ar8030_rhythm_tracker rt;
    ar8030_rhythm_init(&rt, 0.0, 0.0, 0.0);
    for (int k = 0; k < 6; k++) {
        uint32_t tk = (uint32_t)(0xfffff000u + (uint32_t)llround((double)k * AR8030_TDD_CYCLE_5M_US * AR8030_S2_TICKS_PER_US));
        if (ar8030_rhythm_observe_u32(&rt, tk) != 1) {
            fprintf(stderr, "fpvos_view: rhythm tracker observe failed\n");
            return 1;
        }
    }
    ar8030_ul_slot uls;
    if (!rt.locked || ar8030_rhythm_next_ul_u32(&rt, rt.last_tick32 + 1000u, 1000u, &uls) != 0) {
        fprintf(stderr, "fpvos_view: rhythm tracker lock/predict failed\n");
        return 1;
    }

    printf("fpvos_view: self-test OK (MAC + WiMAX LDPC + air-cmd + rhythm, DSP image 0x%08x)\n",
           (unsigned)TG_S2DSP_DSP_IMAGE_BASE);
    return 0;
}

/* In this package's own folder: assets beside bin. Never those of another version, the installed one's say: its radio programs are not ours, and what was
 * measured of them does not hold here. One that is missing: no start */
static int asset_path(const char *rel_name, char *out, size_t cap) {
    char exe[320];
    const ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1u);
    if (n <= 0) return -1;
    exe[n] = 0;
    for (int up = 0; up < 2; up++) { /* the program's name, and bin */
        char *slash = strrchr(exe, '/');
        if (!slash) return -1;
        *slash = 0;
    }
    const int k = snprintf(out, cap, "%s/assets/%s", exe, rel_name);
    return k > 0 && (size_t)k < cap ? 0 : -1;
}

int fpvos_asset_dir(const char *probe, char *out, size_t cap) {
    char path[384];
    if (asset_path(probe, path, sizeof path) != 0 || access(path, R_OK) != 0) return -1;
    *strrchr(path, '/') = 0;
    return snprintf(out, cap, "%s", path) < (int)cap ? 0 : -1;
}

uint8_t *load_asset_file(const char *rel_name, size_t max_len, size_t *out_len) {
    char path[384];
    FILE *f = asset_path(rel_name, path, sizeof path) == 0 ? fopen(path, "rb") : NULL;
    uint8_t *buf = NULL;
    if (f) {
        fseek(f, 0, SEEK_END);
        const long sz = ftell(f);
        fseek(f, 0, SEEK_SET);
        if (sz > 0 && (size_t)sz <= max_len) buf = malloc((size_t)sz);
        if (buf && fread(buf, 1, (size_t)sz, f) != (size_t)sz) {
            free(buf);
            buf = NULL;
        }
        fclose(f);
        if (buf) *out_len = (size_t)sz;
    }
    if (buf) fprintf(stderr, "fpvos_view: loaded %s (%zu B)\n", path, *out_len);
    else fprintf(stderr, "fpvos_view: missing asset %s\n", rel_name);
    return buf;
}

uint8_t *fpvos_load_ap_image(size_t *out_len) {
    return load_asset_file("fpvos_ap.bin", (size_t)TG_S2DSP_AP_STANDALONE_MAX, out_len);
}

uint8_t *fpvos_load_l1c_image(size_t *out_len) {
    return load_asset_file("fpvos_l1c_standalone.bin", 65536u, out_len);
}

uint8_t *fpvos_load_cp_image(size_t *out_len) {
    return load_asset_file("fpvos_cp.bin", 65536u, out_len);
}

int fpvos_dsp_image_load(void) {
    size_t bl = 0u, il = 0u;
    uint8_t *b = load_asset_file("fpvos_dsp_boot.bin", 4096u, &bl), *im = load_asset_file("fpvos_dsp.bin", 0x30000u, &il);
    int rc = b && im ? s2_bridge_dsp_image(b, bl, im, il) : -1;
    if (rc != 0) fprintf(stderr, "fpvos_view: could not stage the DSP image\n");
    free(b);
    free(im);
    return rc;
}

int fpvos_burst_image_load(int m) {
    char name[32];
    size_t bl = 0u, il = 0u;
    snprintf(name, sizeof name, "fpvos_burst%d.bin", m);
    ar8030_burst_tables *t = malloc(sizeof *t);
    uint8_t *b = load_asset_file("fpvos_burst_boot.bin", 0x800u, &bl), *im = load_asset_file(name, (size_t)(TG_S2DSP_DSP_BURST_CELLS_BASE - TG_S2DSP_DSP_BURST_BASE), &il);
    const int rc = t && b && im && ar8030_burst_tables_make(t, m) == 0 ? s2_bridge_burst_image(b, bl, im, il, t->cells, t->thin) : -1;
    if (rc != 0) fprintf(stderr, "fpvos_view: could not stage the DSP image's part for wide links\n");
    free(t);
    free(b);
    free(im);
    return rc;
}

const char *fpvos_run_root(void) {
    const char *r = getenv("TG_RUN_ROOT");
    return r && *r ? r : TG_PATH_RUN;
}

/* Bench: a made-up OSD in DJI's overlay for a while, without radio or picture. */
static int cmd_osd_test(int argc, char **argv) {
    const int seconds = argc > 2 ? atoi(argv[2]) : 20;
    fpvos_osd_link l;
    if (fpvos_osd_link_open(&l, fpvos_run_root()) != 0) return 1;
    int taken = 0;
    for (int t = 0; t < seconds * 10 && !g_stop; t++) {
        ar8030_osd_screen s;
        char line[AR8030_OSD_COLS + 1];
        memset(&s, 0, sizeof s);
        memset(s.cell[0], '-', sizeof s.cell[0]);
        memset(s.cell[AR8030_OSD_ROWS - 1], '-', sizeof s.cell[0]);
        int n = snprintf(line, sizeof line, "FPVOS OSD TEST %d.%d", t / 10, t % 10);
        memcpy(&s.cell[4][15], line, (size_t)n);
        for (int c = 0x20; c < 0x100; c++) s.cell[7 + (c - 0x20) / 32][10 + c % 32] = (uint8_t)c; /* the font */
        fpvos_osd_link_screen(&l, &s);
        if (t % 10 == 0) taken = fpvos_osd_link_tick(&l, 1000 + 100 * (t / 10), 100 - 5 * (t / 10 % 21));
        usleep(100000);
    }
    fpvos_osd_link_close(&l);
    printf("osd-test: %s\n", taken ? "the preload took the screens" : "no preload listening");
    return taken ? 0 : 1;
}

int main(int argc, char **argv) {
    signal(SIGINT, on_signal);
    signal(SIGTERM, on_signal);

    const char *cmd = (argc > 1) ? argv[1] : "";
    if (argc > 2 && !strcmp(cmd, "join") && !strcmp(argv[2], "--session")) g_end_by = FPVOS_END_BY_S;

    if (!strcmp(cmd, "self-test")) return cmd_self_test();
    if (!strcmp(cmd, "session")) return cmd_session(argc, argv);
    if (!strcmp(cmd, "replay")) return cmd_replay(argc, argv);
    if (!strcmp(cmd, "panel-guard")) return panel_out_guard_main(fpvos_video_panel_reset);
    if (!strcmp(cmd, "osd-test")) return cmd_osd_test(argc, argv);
    if (!strcmp(cmd, "decoder")) return argc > 4 ? video_dec_main(atoi(argv[2]), atoi(argv[3]), atoi(argv[4])) : 1; /* started by video_dec.c */

    const int join = !strcmp(cmd, "join"), cal = !strcmp(cmd, "tx-cal"),
              safe = !strcmp(cmd, "tx-safe"), stock = !strcmp(cmd, "stock"), look = !strcmp(cmd, "look"), probe = !strcmp(cmd, "probe");
    if (join || cal || safe || stock || look || probe) {
        const char *why = NULL;
        const int child = probe || (join && argc > 2 && !strcmp(argv[2], "--session")); /* has the lock of who started it */
        if (child && !fpvos_radio_claimed()) {
            fprintf(stderr, "fpvos_view: --session is for the session to start, which has the radio\n");
            return 1;
        }
        if (!child && fpvos_radio_claim(&why) != 0) {
            fprintf(stderr, "fpvos_view: %s\n", why);
            return 1;
        }
        if (join && child) fpvos_session_status_on();
        return join ? cmd_join(argc, argv)
             : look ? cmd_look(argc, argv)
             : probe ? cmd_probe(argc, argv)
             : cal  ? cmd_tx_cal(argc, argv)
             : safe ? cmd_tx_safe(argc, argv)
                    : fpvos_radio_stock() == 0 ? 0 : 1;
    }

    fprintf(stderr, "usage: fpvos_view session|replay <file>|tx-cal|tx-safe|join|osd-test|look|stock|self-test\n");
    return 2;
}
