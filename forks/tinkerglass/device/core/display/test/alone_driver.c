/* Host driver for alone.h. argv: steps. aN: N looks without a home screen, hN: with one, 0.2 s each; j: one look after a minute, without;
 * o: it was started, n: not now. Prints after how many ms alone each start was due. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

#include "alone.h"

int main(int argc, char **argv) {
#define WANT(boot, source, rest) "boot=" boot "\nseq=7\nsource=" source "\nup=1\nchannel=R1\n" rest
    assert(alone_wanted(WANT("b-1", "fpvos", "mhz=5658\n"), "b-1"));
    assert(alone_wanted(WANT("b-1", "nonesuch", "mhz=0\n"), "b-1"));
    assert(!alone_wanted(WANT("b-1", "none", "mhz=0\n"), "b-1"));
    assert(!alone_wanted(WANT("b-1", "fpvos", "mhz=5658\n"), "b-2"));
    assert(!alone_wanted(WANT("b-1", "fpvos", "mhz=5658\n"), "b-10"));
    assert(!alone_wanted(WANT("b-1", "fpvos", "mhz=5658\n"), ""));
    assert(!alone_wanted(WANT("b-1", "fpvos", ""), "b-1") && !alone_wanted("", "b-1") && !alone_wanted("boot=b-1\nsource=\nmhz=1\n", "b-1"));

    alone_watch w = { .at = 1000 };
    int64_t now = 1000;
    for (int a = 1; a < argc; a++) {
        long n = strtol(argv[a] + 1, NULL, 10);
        const int jump = argv[a][0] == 'j', no_home = argv[a][0] != 'h';
        if (argv[a][0] == 'o') { alone_started(&w); continue; }
        if (argv[a][0] == 'n') { alone_not_now(&w); continue; }
        for (n = jump ? 1 : n; n > 0; n--) {
            now += jump ? 60000 : 200;
            if (alone_look(&w, now, no_home)) { printf("%ld ", w.quiet_ms); break; }
        }
    }
    puts(".");
    return 0;
}
