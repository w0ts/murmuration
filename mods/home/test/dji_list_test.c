/* Aircraft that are left out of DJI's list (mods/aircraft_list, the real one) change nothing of what Home reads there: which type is
 * chosen, for every type and every choice of switches. Linux only. SPDX-License-Identifier: AGPL-3.0-or-later */
#define tg_mod_init home_init               /* both parts have these two */
#define tg_mod_changed home_changed
#include "../preload/dji.c"
#undef tg_mod_init
#undef tg_mod_changed
#include <assert.h>
#include "dji_parts.h"

extern int dji_source[0x100], DuStatusMenugUavSwitchDataSource, __vmt_DuStatusMenuUavSwitchDataSource, dji_status_object;
void *EwGetAutoObject(void *, void *);
void *DuStatusMenuUavSwitchItemMenuDataSource_At(void *, int);
int tg_mod_init(const tg_host *);
void tg_mod_changed(int);

static const int TYPES[] = { 152, 159, 182, 158, 289, 124, 140, 141, 120, 126 };
enum { N = sizeof TYPES / sizeof TYPES[0] };
static unsigned g_off;

static int cfg(const char *mod, const char *key, char *out, int cap) {
    (void)mod;
    for (int i = 0; i < N; i++) if (atoi(key + 5) == TYPES[i]) return snprintf(out, (size_t)cap, "%d", !(g_off >> i & 1));
    return -1;
}
static void quiet(char level, const char *who, const char *text, ...) { (void)level; (void)who; (void)text; }
static int yes(void *object) { (void)object; return 1; }

static int type_now(void) {
    g_type = -1;
    usleep((EVERY_MS + 5) * 1000);
    look(NULL);
    return g_type;
}

int main(void) {
    static const tg_host host = { .sdk = TG_SDK_VERSION, .mod_id = "aircraft_list", .log = quiet, .cfg_get = cfg };
    memcpy(&dji_source[DS_TABLE / 4], TYPES, sizeof TYPES);
    dji_source[DS_LENGTH / 4] = N;
    assert(tg_mod_init(&host) == 0);
    U.object = EwGetAutoObject;
    U.connected = U.motors = yes;
    U.status = &dji_status_object;
    U.list = &DuStatusMenugUavSwitchDataSource;
    U.list_class = &__vmt_DuStatusMenuUavSwitchDataSource;
    int rounds = 0, hidden = 0;
    for (int at = 0; at < N; at++)
        for (g_off = 0; g_off < 1u << N; g_off++, rounds++) {
            dji_source[DS_SELECTED / 4] = at;
            int was[0x100];
            memcpy(was, dji_source, sizeof was);
            tg_mod_changed(TG_CHANGED_CONFIG);
            int shown = 0;
            for (int row = 0; row < N; row++) {
                const int there = DuStatusMenuUavSwitchItemMenuDataSource_At(NULL, row) != NULL;
                assert(there == (row == at || !(g_off >> row & 1)));
                shown += there;
            }
            hidden += N - shown;
            assert(shown >= 1 && !memcmp(was, dji_source, sizeof was));
            if (g_off == (1u << N) - 1) assert(type_now() == TYPES[at] && g_linked == 1 && g_motors == 1);
        }
    assert(hidden > 0);
    printf("dji_list: %d choices of switches, the type read stays\n", rounds);
    return 0;
}
