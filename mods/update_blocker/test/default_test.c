/* What cfg_get of the loader (runtime/common/tgc.c, tgc_cfg_get) says of the plugin's settings under $TG_ROOT, and what the plugin makes of
 * "block": a line each. test/default_test.mts runs it.      SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>

#include "policy.h"
#include "tgc.h"

int main(void) {
    static const char *const keys[] = { "block", "spoof", "version" };
    char v[16];
    for (int i = 0; i < 3; i++) {
        v[0] = 0;
        const int n = tgc_cfg_get("tfourj_update_blocker", keys[i], v, sizeof v);
        printf("%s %d %s\n", keys[i], n, v);
        if (!i) printf("blocks %d\n", ub_wanted(n, v));
    }
    return 0;
}
