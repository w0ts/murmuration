/* Host driver for air.h. Arguments: radio/dji, radio/answered, the boot id, this UI's pid, radio/flying is there (0|1). Prints none, maybe or armed, and
 * "flies" when a flight may need its picture at once.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../air.h"

int main(int argc, char **argv) {
    static const char *const SAYS[] = { "none", "maybe", "armed" };
    if (argc != 6) return 2;
    const air_t air = air_of(argv[1], argv[2], argv[3], atoi(argv[4]), atoi(argv[5]));
    printf("%s%s\n", SAYS[air], air_flies(air, argv[1], argv[3]) ? " flies" : "");
    return 0;
}
