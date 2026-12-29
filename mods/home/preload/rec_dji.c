/* rec_dji.c: see rec_dji.h. The ways to DJI's recorder are the Analog mod's (record.c, MacieGx and others).
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <string.h>

#include "rec_dji.h"

/* media_rec_param as libMediaRecorderClient sends it (600 bytes). The server takes the fields `mask` names */
typedef struct {
    uint32_t mask, id;
    uint8_t pad0[0x28];
    uint32_t fps_num, fps_den;          /* 0x30 */
    uint8_t pad1[600 - 0x38];
} rec_param_t;
_Static_assert(sizeof(rec_param_t) == 600, "media_rec_param");
#define PARAM_FPS (1u << 6)
enum { RM_HANDLE = 0x18, RM_ID = 0x2c };        /* RecordManager: its media_recorder handle and record id */

static struct {
    void **instance;                    /* the manager DJI made: we never make it */
    int (*start)(void *), (*stop)(void *), (*state)(void *);
    int (*get)(void *, rec_param_t *), (*set)(void *, rec_param_t *);
    void **media;
    int (*source)(void *, int *);
    _Bool (*source_set)(void *, int, _Bool);
} R;

#define FIND(f, name) (*(void **)&R.f = dlsym(RTLD_DEFAULT, name))
int rec_dji_find(void) {
    FIND(instance, "_ZN13RecordManager9mInstanceE");
    FIND(start, "_ZN13RecordManager11startRecordEv");
    FIND(stop, "_ZN13RecordManager10stopRecordEv");
    FIND(state, "_ZN13RecordManager11getRecStateEv");
    FIND(get, "media_recorder_get_param");
    FIND(set, "media_recorder_set_param");
    FIND(media, "_ZN19MediaServiceManager9mInstanceE");
    FIND(source, "_ZN19MediaServiceManager13getStreamTypeEPi");
    FIND(source_set, "_ZN19MediaServiceManager26setStreamTypeSynchronouslyEib");
    return R.instance && R.start && R.stop && R.state;
}

static void *manager(void) { return R.instance ? __atomic_load_n(R.instance, __ATOMIC_ACQUIRE) : NULL; }

int rec_dji_state(void) {
    void *rm = manager();
    return rm ? R.state(rm) : REC_IDLE;
}

int rec_dji_go(int start) {
    void *rm = manager();
    return !rm ? -1 : start ? R.start(rm) : R.stop(rm);
}

static int param(int set, rec_rate *r) {
    uint8_t *rm = manager();
    void *handle = rm ? *(void **)(rm + RM_HANDLE) : NULL;
    if (!handle || !R.get || !R.set) return -1;
    rec_param_t p;
    memset(&p, 0, sizeof p);
    p.mask = PARAM_FPS;
    p.id = *(uint32_t *)(rm + RM_ID);
    if (set) { p.fps_num = r->num; p.fps_den = r->den; }
    const int bad = set ? R.set(handle, &p) : R.get(handle, &p);
    if (!set && !bad) *r = (rec_rate){ p.fps_num, p.fps_den };
    return bad ? -1 : 0;
}

int rec_same(rec_rate a, rec_rate b) { return a.den && b.den && (uint64_t)a.num * b.den == (uint64_t)b.num * a.den; }
int rec_dji_rate(rec_rate *r) { return param(0, r) == 0 && r->den ? 0 : -1; }
int rec_dji_rate_set(rec_rate r) {
    rec_rate is = { 0, 0 };
    return param(1, &r) == 0 && rec_dji_rate(&is) == 0 && rec_same(is, r) ? 0 : -1;
}

int rec_dji_source(void) {
    int s;
    void *ms = R.media ? __atomic_load_n(R.media, __ATOMIC_ACQUIRE) : NULL;
    if (!ms || !R.source || !R.source_set || R.source(ms, &s) != 0) return REC_SOURCE_UNKNOWN;
    return s == REC_SOURCE_WIRELESS || s == REC_SOURCE_PANEL ? s : REC_SOURCE_UNKNOWN;
}

int rec_dji_source_set(int source) {
    void *ms = R.media ? __atomic_load_n(R.media, __ATOMIC_ACQUIRE) : NULL;
    if (!ms || !R.source || !R.source_set) return -1;
    (void)R.source_set(ms, source, 0);  /* what it answers does not say enough: read back */
    return rec_dji_source() == source ? 0 : -1;
}
