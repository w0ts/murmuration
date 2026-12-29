/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* radio_status.h: what is said of armed, and when it is written.
 *   gcc -std=gnu11 -Wall -Wextra -Werror -I<the header's folder> -o t test/radio_status_test.c && ./t */
#undef NDEBUG
#include <assert.h>
#include "radio_status.h"

static radio_armed a;
static uint64_t texts, said;
static int64_t now;
/* `ms` with a text every 100 ms; what: 1 with DISARMED, 0 without, -1 no text at all. The last answer; *zeros: how often it was 0 */
static int zeros;
static int run(int mhz, int ms, int what) {
    int r = -2;
    zeros = 0;
    for (int t = 0; t < ms; t += 50) {
        now += 50;
        if (what >= 0 && t % 100 == 0) { texts++; said = what ? texts : 0; }
        r = radio_armed_step(&a, mhz, texts, said, now);
        zeros += r == 0;
    }
    return r;
}
static void anew(void) { a = (radio_armed){ 0 }; texts = said = 0; now = 1000; }

static void armed(void) {
    anew();
    assert(run(5806, 5000, -1) == -1 && !zeros);                            /* no text */
    assert(run(5806, 60000, 0) == -1 && !zeros);                            /* never DISARMED: another language, not shown */
    assert(run(5806, 1000, 1) == 0);
    assert(run(5806, 1900, 0) == -1 && !zeros && run(5806, 300, 0) == 1);   /* gone: never 0 again, armed after 2 s */
    assert(run(5806, 60000, 0) == 1 && run(5806, 200, 1) == 0);             /* landed */

    /* the link is lost while disarmed: 0 for 1 s at most, though the text still stands on the screen, and nothing after it */
    assert(run(5806, 950, -1) == 0 && run(5806, 5000, -1) == -1 && !zeros);
    assert(run(5806, 60000, 0) == -1 && !zeros);                            /* back, or another aircraft: armed or not, it is not known */
    assert(run(5806, 300, 1) == 0 && run(5806, 3000, 0) == 1);
    assert(run(5806, 1900, -1) == 1 && run(5806, 5000, -1) == -1);          /* lost while armed */
    assert(run(5806, 5000, 0) == -1 && !zeros);

    /* another channel: what is on the screen is of the one before */
    assert(run(5806, 1000, 1) == 0);
    assert(run(5843, 50, -1) == -1 && run(5843, 5000, -1) == -1 && !zeros);
    texts++;                                                                /* another row came; that one still says DISARMED */
    assert(run(5843, 1000, -1) == -1 && !zeros);
    assert(run(5843, 5000, 0) == -1 && !zeros && run(5843, 200, 1) == 0);

    /* HDZero sends row by row: others come, that with DISARMED does not. Then it is not known, neither 0 nor 1 */
    int r = 0;
    for (int t = 0; t < 10000; t += 50) { now += 50; texts++; r = radio_armed_step(&a, 5843, texts, said, now); if (t >= 1000) assert(r == -1); }
    assert(r == -1);
}

static void due(void) {
#define T(v, x) "source=me\nchannel=R5\nmhz=5806\nvideo=" v "\nsignal=0\n" x
    assert(radio_status_due("", T("0", "at=1\n"), 0) == 1);
    assert(radio_status_due(T("0", "at=1\n"), T("0", "at=1\n"), 99999) == 0);       /* the program said nothing new */
    assert(radio_status_due(T("0", "at=1\n"), T("0", "at=900\n"), 900) == 0 && radio_status_due(T("0", "at=1\n"), T("0", "at=1900\n"), 1900) == 1);
    assert(radio_status_due(T("0", "at=1\n"), T("0", "at=900\n"), -5) == 1);
    assert(radio_status_due(T("1", "at=1\n"), T("0", "at=2\n"), 100) == -1 && radio_status_due(T("1", "at=1\n"), T("0", "at=2\n"), 2000) == 1);
    assert(radio_status_due(T("0", "at=1\n"), T("1", "at=2\n"), 0) == 1);
    assert(radio_status_due(T("1", "at=1\n"), T("1", "armed=1\nat=2\n"), 0) == 1);
    assert(radio_status_due(T("1", "armed=0\nat=1\n"), T("1", "at=2\n"), 0) == 1);
    assert(radio_status_due(T("1", "at=1\n"), T("1", "armed=0\nat=2\n"), 100) == -1);
    assert(radio_status_due(T("1", "armed=1\nat=1\n"), T("1", "at=2\n"), 100) == -1);
    char t[96] = "video=1\n", s[12] = "video=1\n";
    assert(radio_status_end(t, sizeof t, -1, 0) == 0 && !strcmp(t, "video=1\n"));
    assert(radio_status_end(t, sizeof t, 0, 12345) == 0 && !strcmp(t, "video=1\narmed=0\nat=12345\n"));
    assert(radio_status_end(s, sizeof s, 1, 5) == -1 && !strcmp(s, "video=1\n"));
}

int main(void) {
    armed();
    due();
    puts("radio_status_test: all ok");
    return 0;
}
