/* side.c: the C switch and the receivers' side of it, for side_by_side.rs. A command a line, an answer a line.
 *   side <root>        init <now> | choose <source> <channel or -> <mhz> <now> | step <now> <again>
 *                      obey <receiver's number> <source> <running> <now>: what radio_obey.h would do for this root
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <string.h>

#define RADIO_ROOT "/nowhere"         /* only radio_obey_step() is used, which has no files */
#define RADIO_HOME_DIR "/nowhere"
#include "radio.h"
#include "radio_obey.h"

int main(int argc, char **argv) {
    char line[200], word[4][40], boot[320], path[320];
    static radio_switch r;
    radio_obey obey[4] = { { 0 } };
    long long now;
    int i, running, mhz;
    if (argc != 2) return 2;
    snprintf(boot, sizeof boot, "%s/boot", argv[1]);
    snprintf(path, sizeof path, "%s/" RADIO_WANT_FILE, argv[1]);
    setvbuf(stdout, NULL, _IOLBF, 0);
    while (fgets(line, sizeof line, stdin)) {
        if (sscanf(line, "obey %d %39s %d %lld", &i, word[0], &running, &now) == 4 && i >= 0 && i < 4) {
            char id[64];
            radio_boot_id(boot, id, sizeof id);
            const radio_want w = radio_want_load(path, id);
            printf("%d %u\n", radio_obey_step(&obey[i], &w, word[0], running, now), w.seq);
            continue;
        }
        if (!strcmp(line, "again\n")) {             /* DJI's user interface has started again */
            memset(obey, 0, sizeof obey);
            printf("\n");
            continue;
        }
        int said = 0;
        if (sscanf(line, "init %lld", &now) == 1) (void)radio_init(&r, argv[1], boot, now);
        else if (sscanf(line, "step %lld %d", &now, &r.again) == 2) (void)radio_step(&r, now);
        else if (sscanf(line, "choose %39s %39s %d %lld", word[0], word[1], &mhz, &now) == 4)
            said = radio_choose(&r, word[0], strcmp(word[1], "-") ? word[1] : "", mhz, now);
        else return 3;
        printf("%d %d %u %d %d %s\n", said, r.phase, r.seq, r.left, r.phase == RADIO_FAILED && r.named, r.why ? r.why : "");
    }
    return 0;
}
