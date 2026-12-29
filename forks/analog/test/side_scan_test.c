/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* view/side_scan.h: what is asked for, when it rests, what Home reads */
#include "../view/side_scan.h"
static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)
static side_scan s;
static struct iqp_side q;
static void known(void)
{
    static const uint16_t all[] = { 5658, 5669, 5732, 5733, 5790, 5800, 5806, 5880, 5917 };
    struct iqp_side_told t = { .id = SIDE_LOOK };
    side_begin(&s, 5800, all, 9);
    chip_regs_of(5800, t.reg); chip_pll_set(t.reg, chip_pll(t.reg) + 100u); t.reg[SIDE_REGS] = t.reg[SIDE_REGS + 1] = 0x44;
    s.go = 1;
    CHECK(side_ask(&s, &q) && q.id == SIDE_LOOK);
    side_told(&s, &t);
}
static struct iqp_side_told heard(uint32_t id, double level) { const uint32_t p = (uint32_t)(level * level / 16); return (struct iqp_side_told){ .id = id, .state = SIDE_THERE, .n = 10, .sum = { p * 10, p * 5 } }; }

int main(void)
{
    char o[2048];
    known();
    CHECK(s.state == 1 && s.n == 6 && s.at[2] == 5732 && s.at[3] == 5790);     /* 5733 is 5732, and nothing near the picture */
    CHECK(side_ask(&s, &q) && q.id == 1 && side_allowed(q.to, q.n_to) && side_allowed(q.home, q.n_home));
    /* round and round, and nothing when it may not */
    for (int i = 0; i < 6; i++) side_ask(&s, &q);
    CHECK(q.id == 1);
    s.go = 0; CHECK(!side_ask(&s, &q) && !q.id && !q.n_to); s.go = 1;
    /* levels, on the search's scale; a loud one is asked again with less gain */
    struct iqp_side_told t = heard(1, 65); side_told(&s, &t); CHECK(s.dbm[0] == -71);
    t = heard(2, 1500); side_told(&s, &t); CHECK(!s.dbm[1] && s.loud[1]);
    s.next = 1; side_ask(&s, &q); CHECK(q.id == (2 | SIDE_LOUD_BIT));
    t = heard(2 | SIDE_LOUD_BIT, 200); side_told(&s, &t); CHECK(s.dbm[1] == -31 && s.loud[1]);
    t = heard(2 | SIDE_LOUD_BIT, 5); side_told(&s, &t); CHECK(!s.loud[1]);
    t = heard(7, 500); side_told(&s, &t); t = heard(3, 500); t.n = 1; side_told(&s, &t); CHECK(!s.dbm[2]);
    side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strncmp(o, "live analog\nnow 5669\n5800 -55 1\n5658 -71 0\n5669 -", 49));
    side_text(&s, 1, 1, -80, 1, o, sizeof o); CHECK(strstr(o, "say Scan paused: weak picture\n") && !strstr(o, "now"));
    side_text(&s, 0, 0, 0, 0, o, sizeof o); CHECK(!strstr(o, "live") && !strstr(o, "now") && strstr(o, "5658 -71 0\n"));
    side_text(&s, 1, 0, -55, 1, o, 30); CHECK(strlen(o) < 30);
    /* a chip that did not answer: never again */
    t = (struct iqp_side_told){ .state = 1u << 8 }; side_told(&s, &t); CHECK(s.state == -1 && s.why && !side_ask(&s, &q) && !q.id);
    side_text(&s, 1, 0, -55, 1, o, sizeof o); CHECK(!strstr(o, "live"));
    /* other registers than expected; and a radio program that never tells them */
    known(); s.state = 0; t = (struct iqp_side_told){ .id = SIDE_LOOK }; side_told(&s, &t); CHECK(s.state == -1);
    known(); s.state = 0; s.asked = 0; for (int i = 0; i < 101; i++) side_ask(&s, &q);
    CHECK(s.state == -1);

    /* the guard. No picture yet: there is nothing to lose */
    side_guard g = { 0 };
    int64_t now = 1000;
    for (int i = 0; i < 50; i++) CHECK(!side_guard_step(&g, 0, 0, now += 100));
    CHECK(!side_guard_step(&g, 99, 1, now += 100) && !side_guard_step(&g, 93, 1, now += 100));
    CHECK(side_guard_step(&g, 80, 1, now += 100) == 1);
    const int64_t t0 = now;
    while (side_guard_step(&g, 99, 1, now += 100)) { }
    CHECK(now - t0 >= SIDE_REST_MS && now - t0 < SIDE_REST_MS + 200);
    CHECK(side_guard_step(&g, 0, 0, now += 100) == 2);          /* gone: rests as long as it is gone, and twice as long after */
    for (int i = 0; i < 600; i++) CHECK(side_guard_step(&g, 0, 0, now += 100) == 2);
    const int64_t t1 = now;
    while (side_guard_step(&g, 99, 1, now += 100)) { }
    CHECK(now - t1 >= 2 * SIDE_REST_MS);
    for (int i = 0; i < SIDE_CALM_MS / 100; i++) side_guard_step(&g, 99, 1, now += 100);
    side_guard_step(&g, 50, 1, now += 100); CHECK(g.rest == SIDE_REST_MS);

    CHECK(side_word("at=5000\n", 5400) && !side_word("at=5000\n", 6600) && !side_word("at=5000\n", 4800) && !side_word("at=5000", 5000) && !side_word("", 5) && !side_word(NULL, 5));
    printf("%s\n", fails ? "failed" : "ok");
    return fails != 0;
}
