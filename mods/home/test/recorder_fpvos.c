/* fpvOS's part in DJI's UI for recorder_order_test.c: its real guard.c, on its own thread, and its real record.c (beside this one),
 * with a session that is nothing but its lock. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "tg_contract.h"
#undef TG_PATH_RUN
#define TG_PATH_RUN RADIO_ROOT "/run"
#ifdef __APPLE__
#define st_mtim st_mtimespec
#endif
#include "guard.c"

static int g_in;
int stock_osd_flying(void) { return 0; }
int stock_osd_start(const tg_host *host) { (void)host; return 0; }
void stock_osd_session(int on) { __atomic_store_n(&g_in, on, __ATOMIC_RELEASE); }
int stock_osd_in_session(void) { return __atomic_load_n(&g_in, __ATOMIC_ACQUIRE); }
void stock_osd_watch(void) { }
int stock_osd_ui_runs(void) { return 1; }
/* camera_view.c, DJI's code: not here, as in fpvOS's own fpvos_home_test.c */
void camera_view_start(const tg_host *host, const char *run, int (*runs)(void)) { (void)host; (void)run; (void)runs; }
void camera_view_step(void) { }
void camera_view_ready(void) { }
int camera_view_refused(void) { return 0; }
void stock_osd_battery(int ours) { (void)ours; }
void stock_osd_front(const fpvos_front *f) { (void)f; }
void stock_osd_say(int what, int value) { (void)what; (void)value; }

__attribute__((visibility("default"))) void part_picture(int on) {
    static int fd = -1;
    if (on && fd < 0) { fd = open(RADIO_ROOT "/run/fpvos/" TG_FPVOS_LOCK_FILE, O_RDWR | O_CREAT, 0644); if (fd < 0 || flock(fd, LOCK_EX) != 0) abort(); }
    else if (!on && fd >= 0) { close(fd); fd = -1; }
}
__attribute__((visibility("default"))) int part_shows(void) { return stock_osd_in_session() && record_runs(); }
__attribute__((visibility("default"))) void part_init(const tg_host *host) { guard_start(host); }
