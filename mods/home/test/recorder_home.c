/* Home's part for recorder_order_test.c and recorder_mix_test.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "recorder_in.h"
int dji_link(int *lost) { *lost = 0; return 0; }       /* no aircraft: dji.c is not here */

/* What Home's program says for fpvOS twice a second (rust/home/src/fpvos/mirror.rs, front()): that the recorder is Home's. Nobody else tells fpvOS */
static void *says(void *arg) {
    (void)arg;
    (void)mkdir(RADIO_ROOT "/run", 0755);
    (void)mkdir(RADIO_ROOT "/run/fpvos", 0755);
    for (;;) {
        struct timespec t;
        char text[80];
        clock_gettime(CLOCK_MONOTONIC, &t);
        snprintf(text, sizeof text, "readings=1\nrecorder=1\nat=%lld\n", (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000);
        FILE *f = fopen(RADIO_ROOT "/run/fpvos/front.new", "w");        /* whole or not at all, as Home writes it */
        const int bad = !f || fputs(text, f) < 0;
        if ((f && fclose(f) != 0) || bad || rename(RADIO_ROOT "/run/fpvos/front.new", RADIO_ROOT "/run/fpvos/front") != 0) abort();
        usleep(500000);
    }
    return NULL;
}

__attribute__((visibility("default"))) void part_init(const tg_host *host) {
    pthread_t t;
    if (pthread_create(&t, NULL, says, NULL) != 0) abort();
    recorder_init(host);
}
