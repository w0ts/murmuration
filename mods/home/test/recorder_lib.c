/* DJI's side of the recorder, for recorder_test.c and recorder_order_test.c: a library, as on the goggles, behind the hooks.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdint.h>
#include <pthread.h>
#include <string.h>
#include <time.h>

enum { IDLE = 1, STARTING, RECORDING, STOPPING };
int dji_asked, dji_state = IDLE, dji_starts, dji_stops, dji_wrong, dji_keys, dji_active = -1;     /* wrong: a start while it runs, a stop while it does not */
int dji_no_start, dji_no_stop, dji_slow, dji_hangs, dji_no_rate, dji_no_source;          /* slow: a start does not show; hangs: a stop goes on and on */
int dji_fibs;                           /* a start reports an error and begins all the same */
int dji_source = 1, dji_every, dji_every_later;
uint32_t dji_num = 3932160, dji_den = 65536;

/* A start and a stop take a while: ms, 0 at once. More than one thread asks */
int dji_lag;
static int64_t since;
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static int64_t now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000; }
static int is(void) {                   /* under mu */
    if (dji_lag && dji_state == STARTING && now() - since > dji_lag) dji_state = RECORDING;
    if (dji_lag && dji_state == STOPPING && now() - since > dji_lag) dji_state = IDLE;
    return dji_state;
}

static uint8_t manager[0x40];
void *_ZN13RecordManager9mInstanceE;
void *_ZN19MediaServiceManager9mInstanceE = manager;
void dji_up(void) {
    void *h = &dji_num;
    memcpy(manager + 0x18, &h, sizeof h);
    manager[0x2c] = 7;
    _ZN13RecordManager9mInstanceE = manager;
}
void *_ZN13RecordManager11getInstanceEv(void) { dji_up(); return manager; }
int _ZN13RecordManager11getRecStateEv(void *m) {
    (void)m;
    pthread_mutex_lock(&mu);
    dji_asked++;
    const int s = is();
    pthread_mutex_unlock(&mu);
    return s;
}
int _ZN13RecordManager11startRecordEv(void *m) {
    (void)m;
    if (dji_no_start) return -1;
    pthread_mutex_lock(&mu);
    const int no = dji_lag && is() == STOPPING;         /* refused, and no harm done */
    if (!no) {
        if (is() != IDLE) dji_wrong++;
        dji_starts++;
        since = now();
        if (!dji_slow) dji_state = dji_lag ? STARTING : RECORDING;
    }
    pthread_mutex_unlock(&mu);
    return -(no || dji_fibs);
}
int _ZN13RecordManager10stopRecordEv(void *m) {
    (void)m;
    if (dji_no_stop) return -1;
    pthread_mutex_lock(&mu);
    const int no = dji_lag && is() == STARTING;
    if (!no) {
        if (is() != RECORDING) dji_wrong++;
        dji_stops++;
        since = now();
        dji_state = dji_hangs || dji_lag ? STOPPING : IDLE;
    }
    pthread_mutex_unlock(&mu);
    return -no;
}
static int rate(void *h, void *p, int set) {
    uint32_t mask, r[2];
    memcpy(&mask, p, 4);
    if (h != &dji_num || mask != 1u << 6 || ((uint8_t *)p)[4] != 7) return -1;
    if (set) { memcpy(r, (uint8_t *)p + 0x30, 8); if (!dji_no_rate) { dji_num = r[0]; dji_den = r[1]; } return 0; }
    r[0] = dji_num; r[1] = dji_den;
    memcpy((uint8_t *)p + 0x30, r, 8);
    return 0;
}
int media_recorder_get_param(void *h, void *p) { return rate(h, p, 0); }
int media_recorder_set_param(void *h, void *p) { return rate(h, p, 1); }
int _ZN19MediaServiceManager13getStreamTypeEPi(void *m, int *t) { (void)m; *t = dji_source; return 0; }
_Bool _ZN19MediaServiceManager26setStreamTypeSynchronouslyEib(void *m, int t, _Bool keep) { (void)m; (void)keep; if (!dji_no_source) dji_source = t; return 1; }

void _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(void *self, _Bool l, unsigned char t) { (void)self; (void)l; (void)t; dji_keys++; }
int DuQuickBarRecordCaptureItem_configFrameNumber(void *self) { (void)self; return 5; }
void DuQuickBarRecordCaptureItem_OnSetActive(void *self, unsigned char a) { (void)self; dji_active = a; }
void DuQuickBarRecordCaptureItem_onTap(void *self, void *sender) { (void)self; (void)sender; dji_keys++; }

/* capture.c's part, whose own test is the Analog mod's: it writes into another program. Built with -DWITH_CAPTURE */
#ifdef WITH_CAPTURE
int capture_full(int full) { if (!full && dji_every_later) return -1; dji_every = full; return 0; }
#endif
