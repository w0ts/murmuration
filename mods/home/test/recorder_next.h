/* RTLD_NEXT for a Mac's test libraries: the next one in load order, as on the goggles. A Mac's own looks only in what a library
 * was linked with. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifdef __APPLE__
#include <dlfcn.h>
#include <mach-o/dyld.h>
static const char next_me;
static inline void *next_dlsym(void *h, const char *name) {
    Dl_info me;
    if (h != RTLD_NEXT || !dladdr(&next_me, &me)) return dlsym(h, name);
    int after = 0;
    for (uint32_t i = 0; i < _dyld_image_count(); i++) {
        if (_dyld_get_image_header(i) == me.dli_fbase) { after = 1; continue; }
        void *lib = after ? dlopen(_dyld_get_image_name(i), RTLD_NOW | RTLD_NOLOAD | RTLD_FIRST) : 0, *f = lib ? dlsym(lib, name) : 0;
        if (f) return f;
    }
    return 0;
}
#define dlsym next_dlsym
#endif
