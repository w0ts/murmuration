/* Host driver for way_in.h. argv: steps. aN: Home is asked for; hN: a Home with process number N has the screen; d: it has closed as it
 * should; k: it is dead; b: it cannot open its page; s: it can; wN: N ms pass; x: Home is not installed. Prints what the More menu does: "home" or "console" at each m.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include "way_in.h"

int main(int argc, char **argv) {
    way_watch w = { 0 };
    way_record r = { 0 };
    int64_t now = 1000;
    int installed = 1;
    for (int i = 1; i < argc; i++) {
        const int n = atoi(argv[i] + 1);
        switch (argv[i][0]) {
        case 'a': way_asked(&w, &r, now); break;
        case 'h': r = (way_record){ { .magic = TG_LIFE_MAGIC, .beat = 1, .start = 7, .pid = n }, 1 }; break;
        case 'd': r.l.how = TG_LIFE_DONE; r.lives = 0; break;
        case 'k': r.lives = 0; break;
        case 'b': r.l.how = TG_LIFE_BLIND; break;
        case 's': r.l.how = 0; break;
        case 'w': now += n; break;
        case 'x': installed = 0; break;
        case 'm': printf("%s ", way_home(&w, &r, installed, now) ? "home" : "console"); break;
        default: return 2;
        }
    }
    puts("");
    return 0;
}
