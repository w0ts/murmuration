/* A receiver as they were before the home mod had a recorder: it presses DJI's own, from its key and from its worker (as Analog,
 * Raven and OpenOFDM do). For recorder_order_test.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <unistd.h>

#include "radio_rec.h"

int _ZN13RecordManager11getRecStateEv(void *m), _ZN13RecordManager11startRecordEv(void *m), _ZN13RecordManager10stopRecordEv(void *m);
void *_ZN13RecordManager11getInstanceEv(void);

static int g_on;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static int runs(void) { return _ZN13RecordManager11getRecStateEv(_ZN13RecordManager11getInstanceEv()) == 3; }
static void toggle(void) {
    void *m = _ZN13RecordManager11getInstanceEv();
    pthread_mutex_lock(&g_mu);
    (void)(runs() ? _ZN13RecordManager10stopRecordEv(m) : _ZN13RecordManager11startRecordEv(m));
    pthread_mutex_unlock(&g_mu);
}

__attribute__((visibility("default"))) void _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(void *self, _Bool l, unsigned char t) {
    static void (*real)(void *, _Bool, unsigned char);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh");
    if (__atomic_load_n(&g_on, __ATOMIC_ACQUIRE)) toggle();
    else if (real) real(self, l, t);
}

static void *worker(void *arg) {
    radio_rec r = { .served = 0 };
    for (int was = 0;; usleep(100000)) {
        const int on = __atomic_load_n(&g_on, __ATOMIC_ACQUIRE);
        if (radio_rec_step(&r, "old", on, runs())) toggle();
        if (was && !on && runs()) toggle();
        was = on;
    }
    return arg;
}
__attribute__((visibility("default"))) void part_picture(int on) { __atomic_store_n(&g_on, on, __ATOMIC_RELEASE); }
__attribute__((visibility("default"))) int part_shows(void) { return g_on && runs(); }
__attribute__((visibility("default"))) void part_init(const void *host) { pthread_t t; (void)host; if (pthread_create(&t, NULL, worker, NULL) == 0) pthread_detach(t); }
