/* sound_who.h: which of DJI's notes can be a battery warning. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include "sound_who.h"

static int bad, all;
#define CHECK(x) do { all++; if (!(x)) { bad++; printf("line %d: %s\n", __LINE__, #x); } } while (0)

int main(void) {
    who w = { 0 };
    CHECK(!who_other(&w, 5000));                                    /* nobody asked: it may be the battery */
    who_ask(&w, 1, "11-StartRecording.wav", 0, 0, 5000);
    CHECK(who_other(&w, 5000) && who_other(&w, 5000 + WHO_OTHER_MS - 1) && !who_other(&w, 5000 + WHO_OTHER_MS));
    who_ask(&w, 2, "/system/etc/audio/18-WarnLowPower.wav", 1, 10000, 6000);
    CHECK(!who_other(&w, 6000));
    who_ask(&w, 3, "12-StopRecording.wav", 0, 0, 90000);            /* it still repeats: both are possible */
    CHECK(!who_other(&w, 90000));
    who_stop(&w, 2, 100000);
    who_ask(&w, 3, "12-StopRecording.wav", 0, 0, 100000 + WHO_BATTERY_MS - 1);
    CHECK(!who_other(&w, 100000 + WHO_BATTERY_MS - 1) && who_other(&w, 100000 + WHO_BATTERY_MS));

    w = (who){ 0 };                                                 /* one that is not known may be anything */
    who_ask(&w, 1, "13-Connecting.wav", 1, 500, 0);
    CHECK(who_other(&w, 60000));
    who_ask(&w, 2, "99-New.wav", 0, 0, 60000);
    CHECK(!who_other(&w, 60000) && who_other(&w, 60000 + WHO_BATTERY_MS));
    who_ask(&w, 3, NULL, 0, 0, 80000);
    CHECK(!who_other(&w, 80000));

    w = (who){ 0 };                                                 /* what it says of the ones that repeat */
    who_ask(&w, 7, "18-WarnLowPower.wav", 1, 10000, 1000);
    who_ask(&w, 7, "18-WarnLowPower.wav", 1, 10000, 2000);          /* the same again: one */
    CHECK(!who_due(&w, 2000 + WHO_WAIT_MS - 1) && who_due(&w, 2000 + WHO_WAIT_MS) == WHO_LOW);
    CHECK(!who_due(&w, 2000 + WHO_WAIT_MS) && !who_due(&w, 11999 + WHO_WAIT_MS) && who_due(&w, 12000 + WHO_WAIT_MS) == WHO_LOW);
    int ours = 0;                                                   /* DJI makes it itself, a little slower than it says */
    who_ask(&w, 7, "18-WarnLowPower.wav", 1, 10000, 20000);
    for (int64_t t = 20000; t < 3000000; t += 100) { if ((t - 20300) % 11700 == 0) who_note(&w, t); ours += who_due(&w, t) != WHO_NONE; }
    CHECK(!ours && who_waits(&w));
    who_ask(&w, 3, "4-Back.wav", 0, 0, 3000000);
    who_note(&w, 3000100);                                          /* a click: it says nothing about the warning */
    CHECK(who_due(&w, 3000000 + 14000) == WHO_LOW);
    who_stop(&w, 7, 3100000);
    CHECK(!who_waits(&w) && !who_due(&w, 9000000));
    who_ask(&w, 8, "19-WarnBatteryOverheat.wav", 1, 0, 0);          /* never without a pause */
    CHECK(who_due(&w, WHO_WAIT_MS) == WHO_HOT && !who_due(&w, WHO_WAIT_MS + WHO_LEAST_MS - 1));

    w = (who){ 0 };                                                 /* more than it can keep: all stay audible */
    for (unsigned i = 0; i < WHO_ROUNDS + 1; i++) who_ask(&w, 10 + i, "10-ObstacleAvoid.wav", 1, 500, 0);
    CHECK(!who_other(&w, 1000));
    who_ask(&w, 50, "18-WarnLowPower.wav", 1, 10000, 0);            /* and a warning is not lost */
    CHECK(who_due(&w, WHO_WAIT_MS) == WHO_LOW);
    for (unsigned i = 0; i < WHO_ROUNDS + 1; i++) who_ask(&w, 70 + i, "99-New.wav", 1, 500, 0);
    CHECK(who_due(&w, 10000 + WHO_WAIT_MS) == WHO_LOW);
    who_stop(&w, 50, 20000);
    CHECK(!who_waits(&w) && !who_other(&w, 90000));
    printf("who: %d checks, %d failed\n", all, bad);
    return bad != 0;
}
