/* What DJI's radio is set to, and that nothing changes it: dji_link.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "dji_link.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)
#define EXPORT __attribute__((visibility("default")))
#define RUN RADIO_ROOT "/run/radio/"

typedef struct { void *class; int v[6]; } object;
#define OBJECT(name, class_) EXPORT int __vmt_##class_; EXPORT object name = { &__vmt_##class_, { 0 } };
OBJECT(DeviceVTgSettings, DeviceVTSettings)
OBJECT(DeviceVTgPlayerFreq, DeviceVTPlayerFreq)
OBJECT(DeviceVTgPlayerFreqInfo, DeviceVTPlayerFreqInfo)
EXPORT void *EwGetAutoObject(void *o, void *class) { return *(void **)o == class ? o : NULL; }
#define GET(name, i) EXPORT int name(void *o) { return ((object *)o)->v[i]; }
GET(DeviceVTSettings_OnGetmode, 0) GET(DeviceVTSettings_OnGetband, 1) GET(DeviceVTSettings_OnGetbandwidth, 2)
GET(DeviceVTSettings_OnGetRacingMode, 3) GET(DeviceVTSettings_OnGetTransmittingPower, 4)
GET(DeviceVTPlayerFreq_OnGetchnlIdx, 0) GET(DeviceVTPlayerFreqInfo_OnGetFreqNums_Num, 0)

static const char *g_on = "1";
static int g_asked;
static char g_log[200];
static int cfg(const char *mod, const char *key, char *out, int cap) { (void)mod; (void)key; return snprintf(out, (size_t)cap, "%s", g_on); }
static void say(char level, const char *id, const char *f, ...) {
    va_list a;
    (void)level; (void)id;
    va_start(a, f);
    vsnprintf(g_log, sizeof g_log, f, a);
    va_end(a);
    g_asked++;
}

static char g_text[LINK_TEXT + 200];
static const char *has(void) { if (radio_read(RUN "dji_link", g_text, sizeof g_text) < 0) g_text[0] = 0; return g_text; }
static int row(const char *key) { return (int)ours_number(has(), key, -99); }
static void rounds(int armed, int type, int64_t now) { for (int i = 0; i < 3; i++) { dji_link_step("b1", armed, now); dji_link_look(1, type, now); } dji_link_step("b1", armed, now); }
static void ask(int64_t now, int seq, const char *what) {
    char t[200];
    snprintf(t, sizeof t, "boot=b1\nopen=%lld\nseq=%d\nuntil=%lld\n%s\n", (long long)now + 2000, seq, (long long)now + 1000, what);
    CHECK(radio_text_store(RUN "dji_link_wish", t) == 0);
}

int main(void) {
    enum { MINI = 126, O4 = 140 };
    const tg_host host = { .mod_id = "home", .log = say, .cfg_get = cfg };
    int64_t now = 50000;
    DeviceVTgSettings.v[0] = 2; DeviceVTgSettings.v[2] = 2; DeviceVTgSettings.v[4] = 3;
    DeviceVTgPlayerFreq.v[0] = 2; DeviceVTgPlayerFreqInfo.v[0] = 7;
    const object settings = DeviceVTgSettings, freq = DeviceVTgPlayerFreq;
    dji_link_init(&host);
    rounds(0, O4, now);
    CHECK(!has()[0]);                                       /* the panel is closed */
    ask(now, 0, "");
    rounds(0, O4, now);
    CHECK(row("channel") == 2 && strstr(has(), "\nchannel.all=1|2|3|4|5|6|7\n") && row("choice") == 1 && row("band") == 0 && row("bandwidth") == 1 && row("race") == 0);
    CHECK(row("power") == 3 && !strstr(has(), "locked"));
    ask(now, 1, "channel=4");
    rounds(0, O4, now);
    CHECK(g_asked == 1 && row("tried") == 1 && strstr(g_log, "channel, row 4") && row("channel") == 2);
    ask(now, 2, "power=1");
    rounds(0, O4, now);
    CHECK(g_asked == 1 && row("seq") == 2 && row("tried") == 1);        /* there is no such wish */
    for (int armed = -1; armed <= 1; armed += 2) {
        ask(now, 4 + armed, "bandwidth=0");
        rounds(armed, O4, now);
        CHECK(g_asked == 1 && row("bandwidth.locked") == 1 && row("seq") == 4 + armed);
    }
    ask(now, 6, "bandwidth=4");
    rounds(0, O4, now);
    CHECK(g_asked == 1);
    rounds(0, MINI, now += 100);                            /* another aircraft */
    ask(now, 7, "race=1");
    rounds(0, MINI, now += 100);
    CHECK(g_asked == 1 && row("channel") == -99 && row("race") == -99 && row("band") == 0);     /* a camera drone has neither */
    CHECK(!memcmp(&settings, &DeviceVTgSettings, sizeof settings) && !memcmp(&freq, &DeviceVTgPlayerFreq, sizeof freq));
    g_on = "0";
    dji_link_changed();
    ask(now, 8, "band=1");
    rounds(0, O4, now);
    CHECK(!has()[0] && g_asked == 1);
    printf("dji_link: %d checks, %d bad\n", g_n, g_bad);
    return g_bad != 0;
}
