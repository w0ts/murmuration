/* frames.h: the power in the replies as they go out, for fpvos_join_heat_test.c, which includes it once: every level in every region, with and without
 * the session's word, another air unit within one look, and the same one in a new link within one look.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_TEST_FRAMES_H
#define FPVOS_TEST_FRAMES_H

/* What the next replies carry, mW; 0: no power; -1: one there is no number for. The queue alone is not looked at */
static int frames_power(join_ctx *c) {
    int found = 0;
    c->link.have_air = 1;
    c->link.login = 0;
    for (int i = 0; i < 40; i++) {
        uint8_t seq, packet[FPVOS_REPLY_PACKET_MAX], ctl[7], cmd[64];
        const fpvos_link was = c->link;
        const size_t len = fpvos_link_next(&c->link, &seq, packet, ctl);
        if (!was.power_left || c->link.power_left == was.power_left || !len) continue;
        int is = -1;
        for (int mw = 1; is < 0 && mw < 5000; mw++) {
            const uint8_t v[2] = { (uint8_t)mw, (uint8_t)(mw >> 8) };
            const int n = ar8030_build_air_cmd(was.power_no, AR8030_CMD_POWER, v, 2u, cmd, sizeof cmd);
            if (n > 0 && memmem(packet, len, cmd, (size_t)n)) is = mw;
        }
        if (is < 0) return -1;
        if (is > found) found = is;
    }
    return found;
}

/* The unit reports its power */
static void frames_says(join_ctx *c, int mw) {
    ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    r->power = (uint16_t)mw;
    r->count++;
}
static void frames_unit(join_ctx *c, const char *model) {
    ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    r->models++, r->infos++, r->versions++;
    r->fine_power = 1;
    r->has |= AR8030_AIR_PWR400;
    (void)snprintf(r->model, sizeof r->model, "%s", model);
}

/* It has ignored every request, and comes back between two looks: a new link, so it is asked again. In the same link it is not */
static void frames_again(join_ctx *c, uint64_t now) {
    for (int anew = 0; anew < 2; anew++) {
        int asked = 0;
        rv_word(c, UNIT, 25, 20);
        c->link.links = 1u;
        join_air(c, 0, now);
        rv_unit(c, UNIT);
        frames_unit(c, "Nexus X5");
        for (int s = 1; s < 30; s++) {
            if (s == 20 && anew) c->link.power_left = 0, c->link.links++; /* as its login does */
            frames_says(c, 501);
            join_air(c, 1, now + (uint64_t)s * 1000000u);
            const int is = frames_power(c);
            assert(is == 0 || is == 25);
            if (s < 20) asked += is == 25;
            else if (is) asked += 100;
        }
        if (asked != (int)FPVOS_AIR_TRIES + (anew ? 100 * (int)FPVOS_AIR_TRIES : 0)) {
            fprintf(stderr, "%s: asked %d times, and %d times after 20 s\n", anew ? "a new link within one look" : "the same link", asked % 100, asked / 100);
            abort();
        }
        now += 40000000u;
    }
}

static void test_frames(void) {
    static const char *const cc[] = { "US", "DE", "CN", "--", "" }, *const model[] = { "Nexus X5", "Ascent GT Pro" };
    flight f;
    int n = 0, asked = 0;
    settings_are("");
    fly(&f, 0, COOL, 1u, 0u);
    f.k.stop = 1;
    pthread_join(f.t, NULL);
    join_ctx *c = f.c;
    c->session = 1;
    c->data = "assets";
    ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    *r = (ar8030_air_report){ .temp_c = 50, .low_power = 0, .low_setting = 1 };
    uint64_t now = 10000000u;
    for (size_t i = 0; i < sizeof cc / sizeof cc[0]; i++)
        for (int m = 0; m < 2; m++)
            for (int word = -1; word < 2 * FPVOS_AIR_LEVELS; word++) /* -1: none for this unit */
                for (int has = 0; has < FPVOS_AIR_LEVELS; has++) {
                    const int mw = word < 0 ? 0 : k_fpvos_air[word / 2].mw + (word / 2 && word % 2);
                    const int own = k_fpvos_air[has].mw + (has != 0);
                    c->region = fpvos_region_of(cc[i]);
                    rv_word(c, word < 0 ? 0u : UNIT, mw ? mw : 501, 20);
                    join_air(c, 0, now);
                    rv_unit(c, UNIT);
                    frames_unit(c, model[m]);
                    for (int s = 1; s < 5; s++) { /* without a word: the region's limit at once, 25 mW after 2 s */
                        frames_says(c, own);
                        join_air(c, 1, now + (uint64_t)s * 1000000u);
                        const int is = frames_power(c);
                        const int most = mw ? mw : s <= 1 ? own : own > 25 ? own : 25;
                        if (is < 0 || is > c->region.mw + 1 || is > most) {
                            printf("region \"%s\", %s, word %d, it has %d, %d s: the frame asks for %d\n", cc[i], model[m], mw, own, s, is);
                            abort();
                        }
                        n++, asked += is > 0;
                    }
                    now += 10000000u;
                }
    assert(asked > n / 20); /* and something was asked for */

    /* A reports more than its word and does not obey; B, which has 25 mW, logs in between two looks: what A has reported is not asked of it */
    c->region = fpvos_region_of("US");
    for (int i = 0; i < 2 * 2 * 2 * 3; i++) {
        static const int word[] = { 25, 201, 501 };
        const int late = i & 1, m = i >> 1 & 1, has = i >> 2 & 1 ? 4001 : 2001;
        rv_word(c, UNIT, word[i >> 3], 20);
        join_air(c, 0, now);
        rv_unit(c, UNIT);
        frames_unit(c, model[m]);
        frames_says(c, has);
        join_air(c, 1, now + 1000000u);
        (void)frames_power(c);
        c->link.power_left = 0; /* as its login does */
        rv_unit(c, UNIT + 1u);
        for (int s = 2; s < 4; s++) {
            if (s == 3 || late) frames_unit(c, model[m]), frames_says(c, 25); /* it has reported by the first look, or by the second */
            join_air(c, 1, now + (uint64_t)s * 1000000u);
            const int is = frames_power(c);
            if (is > 25 || is < 0) { printf("%s, word %d, it has %d, then B within one look, %d s: the frame asks for %d\n", model[m], word[i >> 3], has, s, is); abort(); }
        }
        now += 10000000u;
    }
    frames_again(c, now);
    join_air(c, 0, now);
    (void)landed_none(&f);
}

#endif
