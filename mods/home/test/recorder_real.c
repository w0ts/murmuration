/* The other receivers' real record.c as parts for recorder_order_test.c and recorder_mix_test.c: a worker that does what theirs
 * (entry.c) does with the recorder, and a picture that is a switch. Built once each: -DPART_ANALOG, -DPART_RAVEN, -DPART_HDZERO.
 * Linux only, as they are. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <pthread.h>
#include <string.h>
#include <unistd.h>

#include "record.h"
#include "stock_ui.h"
#include "radio_rec.h"
#if __has_include("recorder_move.h")
#define MOVES 1                         /* it can leave recording to Home: when it is named in config/home_records */
#else
#define MOVES 0
#endif

static int g_picture, g_shown;
static int shown(void) { return __atomic_load_n(&g_shown, __ATOMIC_ACQUIRE); }

#if defined PART_HDZERO
#define ME "open_ofdm"
#define START ofdm_record_start
#define RUNS ofdm_record_runs
int ofdm_stock_ui_active(void) { return shown(); }
static void before(int on) { (void)on;
#if MOVES
    if (on) ofdm_record_home(1, 10000);
#endif
}
static void step(int on) {
    ofdm_record_live(on);
    ofdm_record_step(on, -1, on ? 10000 : 0);
#if MOVES
    if (!on) ofdm_record_home(0, 0);
#endif
}
static int homes(void) { return 0; }    /* it keeps Record */
static void press(int runs) { (void)runs; (void)ofdm_record_press(OFDM_RECORD_BY_QUICK_BAR, 0); }
#else
#define START record_start
#define RUNS record_runs
int stock_ui_analog(void) { return shown(); }
#ifdef PART_ANALOG
#define ME "analog"
int stock_ui_post(void (*fn)(void *), void *arg) { fn(arg); return 0; }     /* DJI's UI thread is this one here */
#define STATUS "state=viewing\nstandard=NTSC\nvideo=1\n"
static void home(int on) { (void)on;
#if MOVES
    (void)record_home(on, on ? STATUS : NULL);
#endif
}
static void step(int on) { if (!on) home(0); record_step(on, on ? STATUS : NULL); }
#else
#define ME "raven"
#include <sys/system_properties.h>
int __system_property_get(const char *name, char *value) { (void)name; strcpy(value, "38460"); return 5; }
#define STATUS "state=viewing\nstandard=NTSC\nvideo=1\n"
static void home(int on) { (void)on;
#if MOVES
    (void)record_home(on, on ? STATUS : NULL, on);
#endif
}
static void step(int on) { if (!on) home(0); record_panel_locked(on); record_step(on, on ? STATUS : ""); }
#endif
static void before(int on) { if (on) home(1); }
#if MOVES
static int homes(void) { return record_is_homes(); }
#else
static int homes(void) { return 0; }
#endif
#ifdef REC_BY_NAME                      /* Analog since analog.4-record.patch */
static void press(int runs) { record_request(runs ? REC_ASK_STOP : REC_ASK_START); }
#else
static void press(int runs) { (void)runs; (void)record_press(RECORD_BY_QUICK_BAR, 0); }
#endif
#endif

static void *worker(void *arg) {
    static radio_rec r;
    for (;; usleep(250000)) {
        const int on = __atomic_load_n(&g_picture, __ATOMIC_ACQUIRE);
        before(on);
        __atomic_store_n(&g_shown, on, __ATOMIC_RELEASE);
        step(on);
        const int runs = RUNS();
        if (!homes() && radio_rec_step(&r, ME, on, runs)) press(runs);
    }
    return arg;
}

__attribute__((visibility("default"))) void part_picture(int on) { __atomic_store_n(&g_picture, on, __ATOMIC_RELEASE); }
__attribute__((visibility("default"))) int part_shows(void) { return shown() && RUNS(); }
__attribute__((visibility("default"))) const char *part_me(void) { return ME; }
__attribute__((visibility("default"))) void part_init(const tg_host *host) {
    pthread_t t;
    START(host);
    if (pthread_create(&t, NULL, worker, NULL) == 0) pthread_detach(t);
}
