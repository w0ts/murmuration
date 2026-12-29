/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include "status.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

int main(void) {
    rx_status s = status_parse("");
    CHECK(s.video == -1 && s.signal == -1 && !status_is(&s, "", "") && !status_is(&s, "analog", "R5"));
    s = status_parse("source=analog\nchannel=R5\nmhz=5806\nvideo=1\nsignal=3\n");
    CHECK(status_is(&s, "analog", "R5") && s.mhz == 5806 && s.video == 1 && s.signal == 3);
    CHECK(!status_is(&s, "raven", "R5") && !status_is(&s, "analog", "R4"));
    s = status_parse("source=fpvos\nchannel=CH 15\nvideo=0");
    CHECK(status_is(&s, "fpvos", "CH 15") && s.video == 0 && s.signal == -1);
    s = status_parse("video=7\nsignal=9\nsignal=x\nnew=1\n\nsource=a-name-much-longer-than-it-may-be\nchannel=much too long\n");
    CHECK(s.video == -1 && s.signal == -1 && s.source[15] == 0 && s.channel[7] == 0);
    printf("status: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
