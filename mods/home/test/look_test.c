/* look_test: HDZero's picture values are the ones of its own viewer (forks/open_ofdm/view/look.h). SPDX-License-Identifier: AGPL-3.0-or-later */
#define LOOK_N3 0
#include "view/look.h"
#undef LOOK_OWN

#include "look.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

int main(void) {
    CHECK(LOOKS == (int)LOOK_VALUES && !strcmp(LOOK_NAME[LOOK_CUSTOM], LOOK_OWN) && strstr(LOOK_CONF, "/" LOOK_FILE));
    for (int i = 0; i < LOOKS; i++) {
        const look_kind *a = &LOOK_KIND[i];
        const look_field_t *b = &LOOK_FIELD[i];
        CHECK(!strcmp(a->key, b->key) && !strcmp(a->label, b->label) && !strcmp(a->unit, b->unit));
        CHECK(a->min == b->min && a->max == b->max && a->step == b->step && a->neutral == b->neutral);
    }
    look_values l = { { 0 } };
    for (int i = 0; i < LOOK_CUSTOM; i++) CHECK(look_preset(LOOK_NAME[i], &l) && !memcmp(&l, &LOOK_PRESET[i], sizeof l));
    CHECK(!look_preset("Custom", &l));
    /* what Home writes the viewer reads, and the other way round */
    const char *const texts[] = { "", "brightness=-12\ncontrast=95\nsaturation=130\ngamma=75\nwarmth=-3\n", "gamma=9999\nwarmth=x\nbrightness=-9999\n" };
    for (int i = 0; i < 3; i++) {
        char out[256];
        look_set_t theirs;
        const look_values ours = look_read(texts[i]);
        look_parse(texts[i], &theirs);
        CHECK(!memcmp(&ours, &theirs, sizeof ours));
        look_text(&ours, out, sizeof out);
        look_parse(out, &theirs);
        CHECK(!memcmp(&ours, &theirs, sizeof ours));
    }
    char s[24];
    l = look_read("");
    look_say(&l, 3, s, sizeof s); CHECK(!strcmp(s, "1.00"));
    look_say(&l, 0, s, sizeof s); CHECK(!strcmp(s, "0"));
    look_say(&l, 1, s, sizeof s); CHECK(!strcmp(s, "100%"));
    l = look_step(&l, 0, 1); look_say(&l, 0, s, sizeof s); CHECK(!strcmp(s, "+2") && l.v[0] == 2);
    for (int i = 0; i < 50; i++) l = look_step(&l, 4, -1);
    CHECK(l.v[4] == -10 && look_part(&l, 4) == 0 && look_part(&l, 2) == 50);
    printf("look: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
