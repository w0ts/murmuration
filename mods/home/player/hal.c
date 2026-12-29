/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "hal.h"

#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static void *g_hal_lib, *g_codec_lib;

static int find(void *lib, const char *name, void *to) {
    void *f = dlsym(lib, name);
    if (!f) { fprintf(stderr, "player: missing %s\n", name); return 0; }
    memcpy(to, &f, sizeof f);
    return 1;
}

static int functions(hal *h) {
    const struct { void *lib; const char *name; void *to; } F[] = {
        { g_hal_lib, "duss_hal_initialize", &h->initialize },
        { g_hal_lib, "duss_hal_device_open", &h->device_open },
        { g_hal_lib, "duss_hal_device_start", &h->device_start },
        { g_hal_lib, "duss_hal_device_close", &h->device_close },
        { g_hal_lib, "duss_hal_mem_alloc", &h->mem_alloc },
        { g_hal_lib, "duss_hal_mem_map", &h->mem_map },
        { g_codec_lib, "duss_hal_vdec_decstrm", &h->decstrm },
        { g_hal_lib, "duss_hal_display_open", &h->display_open },
        { g_hal_lib, "duss_hal_display_close", &h->display_close },
        { g_hal_lib, "duss_hal_display_aquire_plane", &h->aquire_plane },
        { g_hal_lib, "duss_hal_display_release_plane", &h->release_plane },
        { g_hal_lib, "duss_hal_display_register_frame_cycle_callback", &h->on_shown },
        { g_hal_lib, "duss_hal_display_push_frame", &h->push_frame },
        { g_hal_lib, "duss_hal_display_plane_blending_set", &h->blending_set },
    };
    for (size_t i = 0; i < sizeof F / sizeof *F; i++) if (!find(F[i].lib, F[i].name, F[i].to)) return 0;
    return 1;
}

static int devices(hal_dev *d) {
    d[0].name = "/dev/vdec0";
    d[1].name = "/dev/ion0";
    d[2].name = "/dev/dji_display";
    return find(g_codec_lib, "duss_hal_attach_vdec", &d[0].attach) && find(g_codec_lib, "duss_hal_detach_vdec", &d[0].detach) &&
           find(RTLD_DEFAULT, "duss_hal_attach_ion_mem", &d[1].attach) && find(RTLD_DEFAULT, "duss_hal_detach_ion_mem", &d[1].detach) &&
           find(g_hal_lib, "duss_hal_attach_disp", &d[2].attach) && find(g_hal_lib, "duss_hal_detach_disp", &d[2].detach);
}

const hal *hal_load(void) {
    static hal h;
    static hal_dev table[4];        /* the last one stays empty. The library keeps a pointer to it */
    g_hal_lib = dlopen("libduml_hal.so", RTLD_NOW | RTLD_GLOBAL);
    g_codec_lib = dlopen("libduml_vcodec.so", RTLD_NOW | RTLD_GLOBAL);
    if (!g_hal_lib || !g_codec_lib) { fprintf(stderr, "player: %s\n", dlerror()); return NULL; }
    if (!functions(&h) || !devices(table)) return NULL;
    const int r = h.initialize(table);
    if (r != 0) fprintf(stderr, "player: duss_hal_initialize: %d\n", r);
    return r == 0 ? &h : NULL;
}
