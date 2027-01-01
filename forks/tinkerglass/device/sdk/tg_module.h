/*
 * tg_module.h — where a mod's file is (header only): in the installed version, or in the folder of the module that brings the mod,
 * on /data. tgd writes at every start which modules run (run/modules, device/runtime/tgd/modules.h). For programs without the
 * runtime's tgc.c, whose tgc_installed says the same.
 *
 *   char p[256];
 *   tg_module_file(p, sizeof p, "/vendor/tinkerglass/current", "/data/tinkerglass/run", "hello", "assets/x.bin");
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_MODULE_H
#define TG_MODULE_H

#include <stdio.h>
#include <string.h>

#include "tg_contract.h"

/* version: the installed version's folder. run: tinkerglass' run folder. out is always a path, whether the file is there or not */
static inline char *tg_module_file(char *out, size_t n, const char *version, const char *run, const char *mod, const char *file) {
    char line[512], report[300];
    snprintf(out, n, "%s/mods/%s/%s", version, mod, file);
    snprintf(report, sizeof report, "%s/modules", run);
    FILE *f = fopen(report, "re");
    if (!f) return out;
    while (fgets(line, sizeof line, f)) {
        char name[64], folder[80], how[8], more;
        /* another word than "runs": why it does not */
        if (sscanf(line, "module %63s %79s %7s %c", name, folder, how, &more) != 3 || strcmp(how, "runs") || strcmp(name, mod)) continue;
        if (folder[0] == 'v' && !strchr(folder, '/')) snprintf(out, n, "%s/modules/%s/%s/%s", TG_PATH_DATA_ROOT, mod, folder, file);
        break;
    }
    fclose(f);
    return out;
}

#endif /* TG_MODULE_H */
