/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* plane.c: see plane.h. display.c takes its crop off before the plane changes hands. When dji_media_server dies with the
 * camera view open nobody does, and whether the display driver forgets the crop then is not known: the next picture on the
 * plane, maybe a flight's, would be cut. The calls are those of tinkerglass's pcdisplay (bridge/dispout.c). */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>

#include "plane.h"

#define VIDEO0 4
#define ACQUIRE_MODE 6
#define EYES 2

struct crop {
    uint8_t en, pad[3];
    uint32_t x, y, w, h;
};

static struct {
    int (*device_open)(const char *, void *, void **);
    int (*device_close)(void *);
    int (*open)(void *, void **, uint8_t);
    int (*close)(void *, void **);
    int (*acquire)(void *, uint8_t, int8_t *);
    int (*release)(void *, int8_t);
    int (*crop)(void *, int8_t, struct crop *);
} H;

static int load(void) {
    static const struct { const char *name; void **to; } all[] = {
        { "duss_hal_device_open", (void **)&H.device_open },
        { "duss_hal_device_close", (void **)&H.device_close },
        { "duss_hal_display_open", (void **)&H.open },
        { "duss_hal_display_close", (void **)&H.close },
        { "duss_hal_display_aquire_plane", (void **)&H.acquire },
        { "duss_hal_display_release_plane", (void **)&H.release },
        { "duss_hal_display_plane_crop_set", (void **)&H.crop },
    };
    void *lib = dlopen("libduml_hal.so", RTLD_NOW | RTLD_GLOBAL);
    if (!lib) return -1;
    /* as the receivers and pcdisplay do before they open the display */
    struct { const char *path; void *attach, *detach, *arg; } devs[2] = {
        { "/dev/dji_display", dlsym(lib, "duss_hal_attach_disp"), dlsym(lib, "duss_hal_detach_disp"), NULL }, { 0 } };
    int (*initialize)(void *) = (int (*)(void *))dlsym(lib, "duss_hal_initialize");
    static __typeof__(devs) kept;           /* the library may keep the list */
    kept[0] = devs[0];
    if (!initialize || !kept[0].attach || !kept[0].detach || initialize(kept) != 0) return -1;
    for (size_t i = 0; i < sizeof all / sizeof *all; i++)
        if (!(*all[i].to = dlsym(lib, all[i].name))) return -1;
    return 0;
}

/* One eye. *what: the call that failed */
static int eye_off(void *dev, uint8_t eye, int (*may)(void), const char **what) {
    void *disp = NULL;
    int8_t plane = VIDEO0;
    int r;
    if ((r = H.open(dev, &disp, eye)) != 0) return *what = "display", r;
    if (!may()) *what = "not now", r = -1;
    else if ((r = H.acquire(disp, ACQUIRE_MODE, &plane)) != 0) *what = "plane";
    else {
        struct crop off = { 0 };
        if (plane != VIDEO0) *what = "another plane", r = -1;
        else if ((r = H.crop(disp, plane, &off)) != 0) *what = "crop";
        const int gone = H.release(disp, plane);
        if (gone != 0 && r == 0) *what = "release", r = gone;
    }
    H.close(dev, &disp);
    return r;
}

int plane_crop_off(int (*may)(void), char *why, size_t cap) {
    uint32_t zero = 0;
    void *dev = NULL;
    int rc = -1, r;
    why[0] = 0;
    if (load() != 0) snprintf(why, cap, "no display library");
    else if ((r = H.device_open("/dev/dji_display", &zero, &dev)) != 0) snprintf(why, cap, "no display device: %d", r);
    else {
        rc = 0;
        for (uint8_t eye = 0; eye < EYES; eye++) {
            const char *what = "";
            if ((r = eye_off(dev, eye, may, &what)) == 0) continue;
            const size_t n = __builtin_strlen(why);
            snprintf(why + n, cap - n, "%seye %d, %s: %d", n ? "; " : "", eye, what, r);
            /* a second eye that cannot be opened is none */
            if (eye == 0 || __builtin_strcmp(what, "display")) rc = -1;
        }
        H.device_close(dev);
    }
    return rc;
}
