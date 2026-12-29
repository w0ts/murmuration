/* firmware.h: the numbers and the ways of DJI's UI that ask.c relies on were read in fw 01.00.1600. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_FIRMWARE_H
#define HOME_FIRMWARE_H

#include <string.h>
#ifdef __ANDROID__
#include <sys/system_properties.h>
#endif

static inline int firmware_known(void) {
#ifdef __ANDROID__
    char v[PROP_VALUE_MAX] = "";
    return __system_property_get("ro.build.version.incremental", v) > 0 && !strcmp(v, "38460");
#else
    return 1;
#endif
}

#endif
