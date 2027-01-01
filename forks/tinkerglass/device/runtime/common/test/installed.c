/* tgc_installed for each argument, under $TG_ROOT; --module <run folder> <mod> <file>: tg_module.h. SPDX-License-Identifier: AGPL-3.0-or-later */
#include "tg_module.h"
#include "tgc.h"

int main(int argc, char **argv) {
    char out[TGC_PATH_MAX];
    if (argc == 5 && !strcmp(argv[1], "--module")) { puts(tg_module_file(out, sizeof out, TG_PATH_CURRENT, argv[2], argv[3], argv[4])); return 0; }
    for (int i = 1; i < argc; i++) puts(tgc_installed(out, sizeof out, argv[i]));
    return 0;
}
