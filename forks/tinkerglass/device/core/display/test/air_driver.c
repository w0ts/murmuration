/* Host driver for air.h. Arguments: radio/dji, radio/answered, the boot id, this UI's pid, radio/flying is there (0|1), and
 * whether the first is a word of this moment (0|1) and it is well after power-on (0|1). Prints none, maybe or armed, and
 * "flies" when a flight may need its picture at once; then what Home hears of it in a later session (air_again), and
 * "lets" when something may cover DJI's picture, "asks" when the user is asked before (air_over).
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../air.h"

int main(int argc, char **argv) {
    static const char *const SAYS[] = { "none", "maybe", "armed" };
    if (argc != 6 && argc != 8) return 2;
    const air_t air = air_of(argv[1], argv[2], argv[3], atoi(argv[4]), atoi(argv[5]));
    printf("%s%s\n", SAYS[air], air_flies(air, argv[1], argv[3]) ? " flies" : "");
    printf("%d\n", air_again(air, argv[1], atoi(argv[4])));
    if (argc == 8) {
        const int flying = atoi(argv[5]), fresh = atoi(argv[6]), late = atoi(argv[7]);
        const air_over_t over = air_over(argv[1], argv[2], argv[3], atoi(argv[4]), flying, fresh, late);
        if (over == AIR_ASKS) puts("asks");
        if (air_lets(argv[1], argv[2], argv[3], atoi(argv[4]), flying, fresh, late)) puts("lets");
    }
    return 0;
}
