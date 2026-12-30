/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* After a sleep of the goggles: what scan_live (view/scan.c) stamps is fresh for the channel list, which asks tgc_mono_ms() of the
 * runtime (device/runtime/common/tgc.c, linked here as it is). Everything is built with -Dclock_gettime=slept_clock. */
#include <sys/syscall.h>
#include <time.h>
#include "../view/scan.c"
#include "tgc.h"

#define SLEPT_S  3600                   /* CLOCK_MONOTONIC stood still so long */
#define STALE_MS 4000                   /* channels.c, SPEC_STALE_MS */

int slept_clock(clockid_t id, struct timespec *t)
{
    const int r = (int)syscall(SYS_clock_gettime, id, t);
    if (id == CLOCK_BOOTTIME) t->tv_sec += SLEPT_S;
    return r;
}

/* A radio that gives nothing: the first two channels are told as not heard, each with its time */
int radio_open(void) { return 0; }
void radio_close(void) {}
void radio_gain(int db) { (void)db; }
void radio_gain_again(int db) { (void)db; }
int radio_tune(int mhz) { (void)mhz; return -1; }
int radio_start(int antennas, uint32_t flags) { (void)antennas; (void)flags; return -1; }
void radio_stop(void) {}
radio_frame_t *radio_next(int ms) { (void)ms; return NULL; }
void radio_done(void) {}
void fm_cvbs_init(fm_cvbs_demod_t *d, uint32_t rate, int m) { (void)d; (void)rate; (void)m; }
int fm_cvbs_skip(fm_cvbs_demod_t *d, uint32_t n) { (void)d; (void)n; return 0; }
int fm_cvbs_process_phase8(fm_cvbs_demod_t *d, const uint8_t *p, uint32_t n) { (void)d; (void)p; (void)n; return 0; }

int main(int argc, char **argv)
{
    char status[300], scope[300];
    volatile int stop = 0;
    analog_spec_rx_t rx;
    analog_spec_t got;
    if (argc != 2) return 2;
    snprintf(status, sizeof status, "%s/analog.status", argv[1]);
    analog_spec_scope_from_file(status, scope, sizeof scope);
    if (analog_spec_rx_open(&rx, scope, 7) < 0) { perror("rx"); return 2; }
    (void)scan_live(status, 1, 7, &stop);
    if (!analog_spec_rx_read(&rx, &got)) { printf("FAIL: nothing came\n"); return 1; }
    const long long age = (long long)(tgc_mono_ms() - got.ts_ms);
    analog_spec_rx_close(&rx);
    if (age < 0 || age > STALE_MS) { printf("FAIL: a new scan is %lld ms old for the channel list\n", age); return 1; }
    return 0;
}
