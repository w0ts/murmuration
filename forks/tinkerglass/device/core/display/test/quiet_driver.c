/* Host driver for quiet.h. stdin: steps. h<0|1>: the home screen's card is there; a<0|1>: armed; +<ms>: time passes, a round each 20 ms;
 * b: Back. Prints one letter a press: o it opens, - it is dropped. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>

#include "../quiet.h"

int main(void) {
    quiet_t q = { 0 };
    char s[32];
    int home = 0, armed = 0;
    long now = 100000;
    while (scanf("%31s", s) == 1) {
        const long v = strtol(s + 1, NULL, 10);
        if (s[0] == 'h') home = v != 0;
        else if (s[0] == 'a') armed = v != 0;
        else if (s[0] == 'b') putchar(quiet_drops(&q, armed, now) ? '-' : 'o');
        else if (s[0] == '+') for (long end = now + v; now < end; ) { now = now + 20 < end ? now + 20 : end; quiet_round(&q, home, armed, now); }
        else return 2;
        if (s[0] == 'h') quiet_round(&q, home, armed, now);
    }
    putchar('\n');
    return 0;
}
