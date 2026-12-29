/* The camera of a DJI aircraft: dji_camera.c between Home's wish and a made-up aircraft. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "dji_camera.h"
#include "dji_ours_in.h"
#include "radio_obey.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)
#define EXPORT __attribute__((visibility("default")))
#define RUN RADIO_ROOT "/run/radio/"

/* DJI's UI: an aircraft with five exposure settings and no sharpness. Its values are not its rows */
typedef struct { void *class; int v[4]; } object;
#define OBJECT(name, class_) EXPORT int __vmt_##class_; EXPORT object name = { &__vmt_##class_, { 0 } };
OBJECT(DuAbilitySetManagementg, DuAbilitySetManagementG)
OBJECT(DeviceCameragExposure, DeviceCameraExposure)
OBJECT(DeviceCameragColor, DeviceCameraColor)
OBJECT(DeviceCameragEis, DeviceCameraEis)
OBJECT(DeviceCameragSharpness, DeviceCameraSharpness)
OBJECT(DeviceCameragRecord, DeviceCameraRecord)
EXPORT void *EwGetAutoObject(void *o, void *class) { return *(void **)o == class ? o : NULL; }
static int g_refuses, g_sent, g_asked;
#define PROPERTY(name, value, i) EXPORT int name##_OnGet##value(void *o) { return ((object *)o)->v[i]; } \
    EXPORT void name##_OnSet##value(void *o, int to) { if (((object *)o)->v[i] == to) return; g_sent++; if (!g_refuses) ((object *)o)->v[i] = to; }
PROPERTY(DeviceCameraExposure, AeMode, 0)
PROPERTY(DeviceCameraExposure, Ev, 1)
PROPERTY(DeviceCameraExposure, Iso, 2)
PROPERTY(DeviceCameraExposure, ShutterSpeed, 3)
PROPERTY(DeviceCameraColor, WhiteBalanceMode, 0)
PROPERTY(DeviceCameraColor, ColorTemp, 1)
PROPERTY(DeviceCameraEis, Status, 0)
PROPERTY(DeviceCameraSharpness, Value, 0)
PROPERTY(DeviceCameraRecord, Status, 0)

static int g_no_value;
static struct { int item, rows, first; const char *name[4]; } LIST[] = {
    { 8, 2, 1, { "Auto", "Pro" } }, { 10, 3, 14, { "-0.3", "0", "+0.3" } }, { 0, 4, 3, { "100", "200", "400", "800" } }, { 5, 3, 20, { "1/50", "1/60", "1/100" } }, { 12, 2, 0, { "Off", "RockSteady" } } };
static int find(unsigned item) { for (int i = 0; i < 5; i++) if (LIST[i].item == (int)item) return i; return -1; }
EXPORT unsigned char DuAbilitySetManagementG_CheckItemValidity(void *g, unsigned short m, unsigned short item) { (void)g; return m == 1 && find(item) >= 0; }
EXPORT int DuAbilitySetManagementG_GetRunningDynamicAbilitySize(void *g, unsigned short m, unsigned short item) { (void)g; (void)m; return LIST[find(item)].rows; }
EXPORT int DuAbilitySetManagementG_GetRunningUIIndex(void *g, unsigned short m, unsigned short item, int v) { (void)g; (void)m; const int r = v - LIST[find(item)].first; return r < LIST[find(item)].rows ? r : -1; }
EXPORT int DuAbilitySetManagementG_GetRunningNativeIndex(void *g, unsigned short m, unsigned short item, int row) { (void)g; (void)m; return g_no_value ? -1 : LIST[find(item)].first + row; }
EXPORT const unsigned short *DuAbilitySetManagementG_GetShownStringOfUIIndex(void *g, unsigned short m, unsigned short item, int row, unsigned char native) {
    static unsigned short w[24];
    const char *s = LIST[find(item)].name[row];
    (void)g; (void)m; (void)native;
    g_asked++;
    for (int i = 0; i < 24; i++) w[i] = i < (int)strlen(s) ? (unsigned char)s[i] : 0;
    return w;
}

static const char *g_on = "1";
static int cfg(const char *mod, const char *key, char *out, int cap) { (void)mod; (void)key; return snprintf(out, (size_t)cap, "%s", g_on); }
static void say(char level, const char *id, const char *f, ...) { (void)level; printf("%s: %s\n", id, f); }

static char g_text[CAM_TEXT + 200];
static const char *has(void) { if (radio_read(RUN "dji_camera", g_text, sizeof g_text) < 0) g_text[0] = 0; return g_text; }
static int row(const char *key) { return (int)ours_number(has(), key, -99); }
static void rounds(int linked, int armed, int64_t now) {
    for (int i = 0; i < 12; i++) { dji_camera_step("b1", armed, now); dji_camera_look(linked, now); }
    dji_camera_step("b1", armed, now);
}
static void ask(int64_t now, int seq, const char *what) {
    char t[200];
    snprintf(t, sizeof t, "boot=b1\nopen=%lld\nseq=%d\nuntil=%lld\n%s\n", (long long)now + 2000, seq, (long long)now + 1000, what);
    CHECK(radio_text_store(RUN "dji_camera_wish", t) == 0);
}

int main(void) {
    const tg_host host = { .mod_id = "home", .log = say, .cfg_get = cfg };
    int64_t now = 100000;
    DeviceCameragExposure.v[0] = 1; DeviceCameragExposure.v[1] = 15; DeviceCameragExposure.v[2] = 4; DeviceCameragExposure.v[3] = 21;
    DeviceCameragColor.v[0] = CAM_WB_AUTO; DeviceCameragColor.v[1] = 56;
    dji_camera_init(&host);
    rounds(1, 0, now);
    CHECK(!has()[0] && g_asked == 0);                       /* the panel is closed: DJI's UI is not asked at all */
    ask(now, 0, "");
    rounds(0, 0, now);
    CHECK(!has()[0] && g_asked == 0);                       /* no aircraft */
    rounds(1, 0, now);
    CHECK(row("mode") == 0 && row("ev") == 1 && row("iso") == 1 && row("shutter") == 1 && row("wb") == 0 && row("eis") == 0 && row("sharp") == -99);
    CHECK(strstr(has(), "\niso.all=100|200|400|800\n") && strstr(has(), "\nwb.all=Auto|2000 K|2100 K|") && strstr(has(), "|10000 K\n"));
    CHECK(row("iso.locked") == 1 && row("shutter.locked") == 1 && row("ev.locked") == -99 && row("eis.locked") == -99);
    CHECK(g_asked == 14);
    rounds(1, 0, now += 300);
    CHECK(g_asked == 14);                                   /* the names once */

    ask(now, 1, "iso=3");
    rounds(1, 0, now);
    CHECK(g_sent == 0 && row("seq") == 1);                  /* locked: answered, not sent */
    ask(now, 2, "mode=1");
    rounds(1, 0, now);
    CHECK(g_sent == 1 && row("mode") == 1 && row("iso.locked") == -99 && row("ev.locked") == 1);
    ask(now, 3, "iso=3");
    rounds(1, 1, now);
    CHECK(g_sent == 2 && DeviceCameragExposure.v[2] == 6 && row("iso") == 3 && row("eis.locked") == 1);
    ask(now, 4, "eis=1");
    rounds(1, 1, now);
    CHECK(g_sent == 2 && row("seq") == 4);                  /* armed */
    rounds(1, -1, now);
    CHECK(row("eis.locked") == 1);
    ask(now, 5, "shutter=2");
    g_refuses = 1;
    rounds(1, 0, now);
    CHECK(g_sent == 3 && row("shutter") == 1 && row("seq") == 5);       /* the aircraft refused: the old value */
    g_refuses = 0;
    ask(now, 6, "wb=37");
    rounds(1, 0, now);
    CHECK(g_sent == 3 && DeviceCameragColor.v[1] == 56);    /* DJI's setters send no value that they have, as read: out of Auto, 5600 K needs another one first */
    DeviceCameragColor.v[0] = 0;
    ask(now, 7, "wb=36");
    rounds(1, 0, now);
    CHECK(row("wb") == 36 && DeviceCameragColor.v[1] == 55);
    ask(now, 8, "iso=0\nmode=0");
    rounds(1, 0, now);
    ask(now, 9, "iso=4");
    rounds(1, 0, now);
    CHECK(row("iso") == 3 && row("mode") == 1);             /* two at once, and a row that is not there */
    DeviceCameragRecord.v[0] = CAM_REC_BEGINS;
    ask(now, 10, "mode=0");
    rounds(1, 0, now);
    CHECK(row("mode") == 1 && row("mode.locked") == 1);
    DeviceCameragRecord.v[0] = 0;

    /* open and disarmed, closed, armed, open again: nothing of the last time counts */
    int sent = g_sent;
    ask(now, 11, "");
    rounds(1, 0, now);
    CHECK(row("eis.locked") == -99 && row("eis") == 0);
    now += 3000;
    rounds(1, 0, now);
    rounds(1, 1, now);
    ask(now, 12, "eis=1");
    for (int i = 0; i < 12; i++) { dji_camera_step("b1", 1, now); dji_camera_look(1, now); CHECK(g_sent == sent); }
    /* the same when it is disarmed, but its names have not come yet; and later it goes */
    now += 3000;
    rounds(1, 0, now);
    ask(now, 13, "eis=1");
    rounds(1, 0, now);
    CHECK(g_sent == sent);
    ask(now, 14, "eis=1");
    rounds(1, 0, now);
    CHECK(g_sent == ++sent && row("eis") == 1);
    /* the row is called otherwise by now, or has no value: nothing is sent, and the new names come */
    LIST[2].name[0] = "50";
    ask(now, 15, "iso=0");
    rounds(1, 0, now);
    CHECK(g_sent == sent && strstr(has(), "\niso.all=50|200|400|800\n"));
    ask(now, 16, "iso=0");
    rounds(1, 0, now);
    CHECK(g_sent == ++sent && DeviceCameragExposure.v[2] == 3);
    g_no_value = 1;
    ask(now, 17, "iso=1");
    rounds(1, 0, now);
    CHECK(g_sent == sent);
    g_no_value = 0;
    /* the aircraft is gone: what it had is not said any more */
    rounds(0, 0, now);
    const int64_t at = ours_number(has(), "at", 0);
    rounds(0, 0, now += 1500);
    CHECK(ours_number(has(), "at", 0) == at);

    g_on = "0";
    dji_camera_changed();
    ask(now, 18, "mode=0");
    rounds(1, 0, now);
    CHECK(!has()[0] && g_sent == sent);
    g_on = "1";                                             /* and it is not done later */
    dji_camera_changed();
    ask(now, 0, "");
    rounds(1, 0, now);
    CHECK(g_sent == sent && row("mode") == 1);
    CHECK(cam_is_named("a|bc|d", 1, "bc") && !cam_is_named("a|bc|d", 1, "b") && !cam_is_named("a|bc|d", 3, "d"));

    char names[16] = "";
    CHECK(cam_name(names, sizeof names, 1, (const unsigned short[]){ 0xb0, 'a', '|', 0x20ac, 0 }) && !strcmp(names, "\xc2\xb0" "a\xe2\x82\xac"));
    CHECK(!cam_name(names, sizeof names, 0, (const unsigned short[]){ 'l', 'o', 'n', 'g', 'l', 'o', 'n', 'g', 'e', 'r', 0 }));
    printf("dji_camera: %d checks, %d bad\n", g_n, g_bad);
    return g_bad != 0;
}
