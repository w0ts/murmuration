/* fpvos_rec_arm_test.c — Record on Arm. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_rec_arm.h"

int main(void) {
    fpvos_rec_arm s = { 0 };
    /* arm: start; the recorder takes a moment; disarm: stop after 3 s */
    assert(fpvos_rec_arm_step(&s, 1, 0, 1000) == FPVOS_REC_START);
    assert(fpvos_rec_arm_step(&s, 1, 0, 1250) == FPVOS_REC_KEEP);
    assert(fpvos_rec_arm_step(&s, 1, 1, 1500) == FPVOS_REC_KEEP);
    assert(fpvos_rec_arm_step(&s, 0, 1, 10000) == FPVOS_REC_KEEP);
    assert(fpvos_rec_arm_step(&s, 0, 1, 12999) == FPVOS_REC_KEEP);
    assert(fpvos_rec_arm_step(&s, 0, 1, 13000) == FPVOS_REC_STOP);
    assert(fpvos_rec_arm_step(&s, 0, 1, 13250) == FPVOS_REC_STOP); /* it did not take: again */
    assert(fpvos_rec_arm_step(&s, 0, 0, 13500) == FPVOS_REC_KEEP && !s.ours);

    /* armed again within 3 s: the same recording goes on */
    memset(&s, 0, sizeof s);
    assert(fpvos_rec_arm_step(&s, 1, 0, 0) == FPVOS_REC_START);
    fpvos_rec_arm_step(&s, 1, 1, 250);
    fpvos_rec_arm_step(&s, 0, 1, 5000);
    assert(fpvos_rec_arm_step(&s, 1, 1, 6000) == FPVOS_REC_KEEP);
    assert(fpvos_rec_arm_step(&s, 1, 1, 9000) == FPVOS_REC_KEEP);

    /* running by hand when armed: never stopped from here */
    memset(&s, 0, sizeof s);
    assert(fpvos_rec_arm_step(&s, 1, 1, 0) == FPVOS_REC_KEEP);
    fpvos_rec_arm_step(&s, 0, 1, 1000);
    assert(fpvos_rec_arm_step(&s, 0, 1, 60000) == FPVOS_REC_KEEP);

    /* stopped by hand while armed: not started again until the next arming */
    memset(&s, 0, sizeof s);
    assert(fpvos_rec_arm_step(&s, 1, 0, 0) == FPVOS_REC_START);
    fpvos_rec_arm_step(&s, 1, 1, 250);
    fpvos_rec_arm_by_hand(&s);
    assert(fpvos_rec_arm_step(&s, 1, 0, 500) == FPVOS_REC_KEEP);
    assert(fpvos_rec_arm_step(&s, 1, 0, 9000) == FPVOS_REC_KEEP);
    fpvos_rec_arm_step(&s, 0, 0, 10000);
    assert(fpvos_rec_arm_step(&s, 1, 0, 11000) == FPVOS_REC_START);

    /* started by hand after disarming, inside the 3 s: left running */
    memset(&s, 0, sizeof s);
    fpvos_rec_arm_step(&s, 1, 0, 0);
    fpvos_rec_arm_step(&s, 1, 1, 250);
    fpvos_rec_arm_step(&s, 0, 1, 1000);
    fpvos_rec_arm_by_hand(&s);
    assert(fpvos_rec_arm_step(&s, 0, 1, 9000) == FPVOS_REC_KEEP);

    /* a recorder that never runs is given up, also across the clock's wrap */
    memset(&s, 0, sizeof s);
    assert(fpvos_rec_arm_step(&s, 1, 0, 0xfffffff0u) == FPVOS_REC_START);
    assert(fpvos_rec_arm_step(&s, 1, 0, 100) == FPVOS_REC_KEEP && s.ours);
    /* asked again every 2 s while armed, four times in all */
    assert(fpvos_rec_arm_step(&s, 1, 0, 2000) == FPVOS_REC_START);
    assert(fpvos_rec_arm_step(&s, 1, 0, 4000) == FPVOS_REC_START);
    assert(fpvos_rec_arm_step(&s, 1, 0, 6000) == FPVOS_REC_START);
    assert(fpvos_rec_arm_step(&s, 1, 0, 8000) == FPVOS_REC_KEEP && !s.ours);

    /* said it runs and failed at once: asked again. Failed later: that recording is over */
    memset(&s, 0, sizeof s);
    fpvos_rec_arm_step(&s, 1, 0, 0);
    fpvos_rec_arm_step(&s, 1, 1, 100);
    fpvos_rec_arm_failed(&s, 200);
    assert(fpvos_rec_arm_step(&s, 1, 0, 2000) == FPVOS_REC_START);
    fpvos_rec_arm_step(&s, 1, 1, 2100);
    fpvos_rec_arm_failed(&s, 9000);
    assert(fpvos_rec_arm_step(&s, 1, 0, 9000) == FPVOS_REC_KEEP && !s.ours);

    /* disarmed before it ran: not asked again */
    memset(&s, 0, sizeof s);
    fpvos_rec_arm_step(&s, 1, 0, 0);
    fpvos_rec_arm_step(&s, 0, 0, 500);
    assert(fpvos_rec_arm_step(&s, 0, 0, 2500) == FPVOS_REC_KEEP && !s.ours);
    puts("fpvos_rec_arm_test: ok");
    return 0;
}
