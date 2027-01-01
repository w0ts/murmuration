/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* visits.h: what stands on the tile of a channel after some visits */
#include "../visits.h"
static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)
static int is(const visits *s, int64_t now, int typical, int least, int most, int age)
{
    visits_now o = { 0 };
    const int ok = visits_say(s, now, &o) && o.typical == typical && o.least == least && o.most == most && o.age == age;
    if (!ok) printf("  has %d, %d to %d, %d ms\n", o.typical, o.least, o.most, o.age);
    return ok;
}

int main(void)
{
    visits s = { 0 };
    visits_now o;
    char text[80];
    CHECK(!visits_say(&s, 1000, &o) && visits_line(&s, 5806, 0, 1000, text, sizeof text, 0) == 0);
    /* the first pass: a few readings */
    visits_add(&s, -90, -91, -88, 0, 1000);
    CHECK(is(&s, 1000, -90, -91, -88, 0) && is(&s, 1500, -90, -91, -88, 500));
    /* short visits: one that met a burst is not typical */
    visits_add(&s, -89, -92, -88, 0, 2000); visits_add(&s, -60, -61, -58, 0, 3000);
    CHECK(is(&s, 3000, -89, -92, -58, 0));
    /* a long visit says itself what is typical: a drone that is switched on is there at once */
    visits_add(&s, -40, -41, -39, 1, 4000);
    CHECK(is(&s, 4000, -40, -92, -39, 0));
    /* old peaks go: after 20 s, but never before four visits */
    memset(&s, 0, sizeof s);
    visits_add(&s, -90, -91, -30, 1, 0);
    for (int i = 1; i <= 6; i++) { visits_add(&s, -90, -91, -88, 1, i * 4500); CHECK(is(&s, i * 4500, -90, -91, i < 5 ? -30 : -88, 0)); }
    memset(&s, 0, sizeof s);
    visits_add(&s, -90, -91, -30, 1, 0);
    for (int i = 1; i <= 5; i++) { visits_add(&s, -90, -91, -88, 1, i * 16000); CHECK(is(&s, i * 16000, -90, -91, i < 4 ? -30 : -88, 0)); }
    /* many quick ones: only so many are kept, the order holds */
    memset(&s, 0, sizeof s);
    for (int i = 0; i < 1000; i++) visits_add(&s, -90, -91 - (i == 999 - VISITS_KEPT), -88 + (i == 1000 - VISITS_KEPT), 1, i * 100);
    CHECK(is(&s, 99900, -90, -91, -87, 0));
    /* least <= typical <= most, whatever was put in, and an age that fits */
    memset(&s, 0, sizeof s);
    visits_add(&s, -50, -45, -55, 1, 5000);
    CHECK(is(&s, 4000, -50, -50, -50, 0) && is(&s, 10000000, -50, -50, -50, VISITS_OLDEST));
    CHECK(visits_line(&s, 5806, 7, 5250, text, sizeof text, 0) == 23 && !strcmp(text, "5806 -50 1 -50 -50 250\n"));
    /* only short ones: no least and greatest yet */
    static visits q;
    visits_add(&q, -50, -55, -45, 0, 5000);
    CHECK(visits_line(&q, 5806, 0, 5250, text, sizeof text, 0) && !strcmp(text, "5806 -50 0 250\n"));
    visits_add(&q, -50, -54, -46, 1, 5500);
    CHECK(visits_line(&q, 5806, 0, 5500, text, sizeof text, 0) && !strcmp(text, "5806 -50 0 -55 -45 0\n"));
    /* what does not fit is left out whole */
    strcpy(text, "x"); CHECK(visits_line(&s, 5806, 1, 5250, text, 20, 1) == 1 && !strcmp(text, "x"));
    printf(fails ? "visits: FAILED\n" : "visits: ok\n");
    return fails != 0;
}
