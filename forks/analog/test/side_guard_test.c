/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* view/side_guard.h: antennas 0 and 1 leave only a clear picture, come back when it gets worse, and look for one that is gone */
#include "../view/side_guard.h"
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)
static side_guard g;
static int64_t now = 1000;
static int away;
static const side_pic GOOD = { .lines = 99, .video = 1, .noise = 5, .db = -55, .share = 45 }, DARK = { .lines = 5, .noise = 280, .share = -1 };

/* n looks at it; the antennas are away when the look before said so. What the last one said */
static int look(side_pic p, int n)
{
    int r = 0;
    while (n--) { p.home = !away; r = side_guard_step(&g, &p, now += 100); away = r == SIDE_RUNS; }
    return r;
}
static void begin(void) { g = (side_guard){ 0 }; away = 0; now += 1000; }
/* a viewer that has run for a while */
static void runs_already(void) { begin(); g.begun = now - SIDE_BEGIN_MS; }
/* how long until it listens, ms */
static int64_t until(side_pic p) { const int64_t t = now; while (look(p, 1) && now - t < 100000) { } return now - t; }
static side_pic with(int lines, int noise, int db, int share) { side_pic p = GOOD; p.lines = lines; p.noise = noise; p.db = db; p.share = share; return p; }

static void a_clear_picture(void)
{
    begin();
    CHECK(look(GOOD, 1) == SIDE_WAITS && until(GOOD) <= 1000);          /* first it is looked at with all four */
    CHECK(look(GOOD, 6000) == SIDE_RUNS);
    /* a little worse with two antennas less, as it is to be: 3 dB, some clicks, a line in twenty */
    CHECK(look(with(95, 20, -58, 45), 6000) == SIDE_RUNS);
}

static void too_weak_to_begin(void)
{
    const side_pic bad[] = { with(99, 60, -70, 45), with(99, SIDE_NOISE + 5, -55, 45), with(99, 5, -77, 45), with(99, 5, -86, 45) };
    for (unsigned i = 0; i < sizeof bad / sizeof *bad; i++) {
        begin();
        for (int k = 0; k < 600; k++) CHECK(look(bad[i], 1) != SIDE_RUNS);
        CHECK(look(bad[i], 1) == (i < 2 ? SIDE_NOISY : SIDE_FAINT) && !strcmp(side_guard_says(g.rests), i < 2 ? "noise" : "weak signal"));
        const int64_t t = until(GOOD);
        CHECK(t >= SIDE_REST_MS && t <= SIDE_REST_MS + 1500);
    }
    begin(); CHECK(look(with(80, 5, -55, 45), 1) == SIDE_POOR && look(with(80, 5, -55, 45), 600) == SIDE_POOR);
    /* a level that is not known is no reason; a picture whose noise is not known is not left */
    begin(); CHECK(look(with(99, 5, 0, -1), 20) == SIDE_RUNS);
    begin(); for (int k = 0; k < 50; k++) CHECK(look(with(99, -1, -55, 45), 1) != SIDE_RUNS);
}

/* The lines stay on time in all of these */
static void worse_while_they_are_away(void)
{
    const struct { side_pic before, then; } w[] = {
        { with(99, 5, -68, 45), with(99, 45, -68, 45) },                                    /* from clean to snowy, still a clear picture */
        { with(99, 45, -70, 45), with(99, SIDE_NOISE + 10, -70, 45) },
        { with(99, 5, -66, 45), with(99, 5, -74, 45) },                                     /* the loudest one was 0 or 1 */
        { with(99, 5, -73, 45), with(99, 5, -80, 45) } };
    for (unsigned i = 0; i < sizeof w / sizeof *w; i++) {
        begin(); CHECK(until(w[i].before) < 1000 && look(w[i].before, 50) == SIDE_RUNS);
        const int64_t t = now;
        while (look(w[i].then, 1) == SIDE_RUNS && now - t < 10000) { }
        CHECK(now - t <= 1200 && g.rests == (i < 2 ? SIDE_NOISY : SIDE_FAINT));
        /* it was the scan: at home all is well again. It rests, each time for longer, and does not come and go */
        int64_t was = until(w[i].before);
        CHECK(was >= SIDE_REST_MS && was < SIDE_REST_MS + 2000);
        for (int k = 0; k < 6; k++) {
            while (look(w[i].then, 1) == SIDE_RUNS) { }
            const int64_t t2 = until(w[i].before);
            CHECK(t2 >= was * 3 / 2 || t2 >= SIDE_REST_MAX);
            was = t2;
        }
        CHECK(was <= SIDE_REST_MAX + 2000);
        CHECK(look(w[i].before, SIDE_CALM_MS / 100 + 5) == SIDE_RUNS);
        while (look(w[i].then, 1) == SIDE_RUNS) { }
        CHECK(g.rest == SIDE_REST_MS);
    }
    /* at the pace of the viewer while they are away: how long from the moment the picture is worse */
    for (unsigned i = 0; i < sizeof w / sizeof *w; i++) {
        begin(); until(w[i].before); look(w[i].before, 50);
        const int64_t t = now;
        side_pic p = w[i].then; p.home = 0;
        while (side_guard_step(&g, &p, now += SIDE_AWAY_LOOK_MS) == SIDE_RUNS && now - t < 5000) { }
        printf("side_guard: called home %d ms after the picture got worse (%s)\n", (int)(now - t), side_guard_says(g.rests));
        CHECK(now - t <= SIDE_QUICK_MS + 2 * SIDE_AWAY_LOOK_MS && g.rests == (i < 2 ? SIDE_NOISY : SIDE_FAINT));
    }
    begin(); until(GOOD); look(GOOD, 50);
    for (int k = 0; k < 300; k++) { side_pic p = with(99, k % 30 < 3 ? 100 : 5, -55, 45); p.home = 0; CHECK(side_guard_step(&g, &p, now += SIDE_AWAY_LOOK_MS) == SIDE_RUNS); }
    /* one bad moment is none: 0.1 s of noise, as a gain step makes */
    begin(); until(GOOD); CHECK(look(GOOD, 50) == SIDE_RUNS && look(with(99, 100, -55, 45), 1) == SIDE_RUNS && look(GOOD, 100) == SIDE_RUNS);
    /* the lines at once: two looks in a row, or one that is bad. A field with a burst of Wi-Fi in it, once a second, is none */
    CHECK(look(with(65, 5, -55, 45), 1) == SIDE_POOR);
    begin(); until(GOOD); look(GOOD, 50);
    for (int k = 0; k < 900; k++) CHECK(look(with(k % 30 ? 99 : 86, 5, -55, 45), 1) == SIDE_RUNS);
    CHECK(look(with(80, 5, -55, 45), 1) == SIDE_RUNS && look(with(80, 5, -55, 45), 1) == SIDE_POOR);
}

/* With a good signal it always scans, whoever carries the picture and however much it changes. Only lines that are lost count */
static void a_strong_signal(void)
{
    const side_pic any[] = { with(99, 2, -50, 21), with(99, 2, -50, 95), with(99, 2, -50, 0), with(99, 75, -60, 45), with(91, 60, -65, 80) };
    for (unsigned i = 0; i < sizeof any / sizeof *any; i++) {
        begin(); CHECK(until(any[i]) <= 600);
        for (int k = 0; k < 600; k++) CHECK(look(any[i], 1) == SIDE_RUNS);
    }
    begin(); until(with(99, 0, -40, 90));
    CHECK(look(with(99, 0, -40, 90), 50) == SIDE_RUNS && look(with(99, 75, -64, 90), 600) == SIDE_RUNS);     /* 24 dB less, and much more noise */
    CHECK(look(with(89, 0, -40, 90), 2) == SIDE_POOR);
    /* strong and noisy is not good; and the first rest is short */
    begin(); CHECK(look(with(99, SIDE_NOISE + 10, -50, 45), 50) == SIDE_NOISY);
    begin(); until(GOOD); look(GOOD, 50); CHECK(look(with(80, 5, -55, 45), 2) == SIDE_POOR); const int64_t t = until(GOOD); CHECK(t >= 900 && t <= 1200);
}

static void no_picture(void)
{
    /* gone: all four for some seconds, then in turns, for as long as there is none */
    begin(); until(GOOD); look(GOOD, 50);
    int64_t t = now;
    CHECK(look(DARK, 1) == SIDE_NONE); while (look(DARK, 1) == SIDE_NONE) { }
    CHECK(now - t >= SIDE_GONE_MS && now - t <= SIDE_GONE_MS + 200);
    for (int round = 0; round < 20; round++) {
        t = now; while (look(DARK, 1) == SIDE_WAITS && now - t < 9000) { }
        CHECK(now - t >= 1000 && now - t <= SIDE_HOME_MS + 100);
        t = now; while (look(DARK, 1) == SIDE_RUNS && now - t < 9000) { }
        CHECK(now - t >= 800 && now - t <= SIDE_AWAY_MS + 100);
    }
    /* something like a picture, in either part: all four stay until it is one, or for some seconds */
    side_pic like = DARK;
    like.lines = 25;
    for (int part = 0; part < 2; part++) {
        while (look(DARK, 1) != (part ? SIDE_RUNS : SIDE_WAITS)) { }
        for (int k = 0; k < 300; k++) CHECK(look(like, 1) == SIDE_NONE);
        for (int k = 0; k < SIDE_GONE_MS / 100 - 1; k++) CHECK(look(DARK, 1) == SIDE_NONE);
        look(DARK, 5);
    }
    /* it is back: they leave it only when it is known */
    while (look(DARK, 1) != SIDE_RUNS) { }
    CHECK(look(GOOD, 1) != SIDE_RUNS && until(GOOD) >= 300);
    /* back within the first seconds */
    look(GOOD, 100); CHECK(look(DARK, 10) == SIDE_NONE); t = until(GOOD); CHECK(t >= SIDE_REST_MS && t < SIDE_REST_MS + 1500);
    /* the last clear picture is long ago: nobody waits for it any more, in turns with a long one elsewhere */
    begin(); until(GOOD); look(GOOD, 50); look(DARK, SIDE_FLOWN_MS / 100 + 80);
    int out = 0; for (int k = 0; k < 720; k++) out += look(DARK, 1) == SIDE_RUNS;
    CHECK(out >= 570 && out <= 630);
}

/* Who opens the panel without a picture looks for a channel (seen on the goggles: rests "weak picture" at 0 s, "no picture" at 3.0,
 * goes on at 8.0, listened at 9.3, panel closed at 14.5) */
static void looking_for_a_channel(void)
{
    /* a viewer that has just started says video for some seconds, whatever there is */
    const side_pic snow = { .lines = 6, .video = 1, .noise = 168, .db = -88, .share = 45 };
    begin(); look(snow, 20);
    CHECK(g.begun && !g.real);
    side_guard_open(&g, now);
    int first = -1, out = 0;
    for (int k = 0; k < 145; k++) { const int r = look(k < 30 ? snow : DARK, 1); if (r == SIDE_RUNS) { out++; if (first < 0) first = k; } CHECK(!side_guard_says(r)); }
    CHECK(first >= 0 && first <= 3 && out >= 118);
    /* at any moment of a turn that began while the panel was closed */
    for (int k = 0; k < 75; k++) { runs_already(); look(DARK, k); side_guard_open(&g, now); CHECK(until(DARK) <= 100); }
    /* a new viewer, another channel: nobody knows yet what is there. All four look first, and the first field can be late */
    side_pic none_yet = { .noise = -1 };
    begin(); CHECK(look(none_yet, 8) == SIDE_WAITS);
    const int64_t t0 = now; side_guard_open(&g, now); CHECK(until(snow) >= SIDE_BEGIN_MS && now - t0 <= SIDE_BEGIN_MS + 200);
    begin(); CHECK(look(DARK, 5) == SIDE_WAITS && look(with(60, 120, -84, 45), 5) == SIDE_POOR);
    /* shapes in the snow, hardly a line on time: a picture that somebody may fly by */
    const side_pic shapes = with(3, 95, -86, 45);
    begin(); for (int k = 0; k < 50; k++) CHECK(look(shapes, 1) != SIDE_RUNS);
    side_guard_open(&g, now); for (int k = 0; k < SIDE_SNOW_MOST_MS / 100; k++) CHECK(look(shapes, 1) == SIDE_POOR);
    /* but some empty channels are like that for long: then they leave, in turns, and stay so */
    CHECK(until(shapes) <= SIDE_LIKE_MS + 100);
    out = 0; for (int k = 0; k < 720; k++) out += look(shapes, 1) == SIDE_RUNS;
    CHECK(out >= 570);
    CHECK(look(with(20, 95, -86, 45), 1) != SIDE_RUNS && look(shapes, 50) == SIDE_POOR);        /* lines: it is one after all */
    /* single looks decide nothing, neither for it nor against it */
    begin(); look(snow, 20); for (int k = 0; k < 600; k++) { side_pic p = snow; if (k % 3 == 0) p.noise = 45; CHECK(look(p, 1) != SIDE_POOR); }
    begin(); look(shapes, 20); for (int k = 0; k < 80; k++) { side_pic p = shapes; if (k % 3 == 0) p.noise = 200; CHECK(look(p, 1) == SIDE_POOR); }
    /* an empty channel that goes up and down, some seconds each: all in all it is not waited for longer */
    int waited = 0; begin(); side_guard_open(&g, now);
    for (int k = 0; k < 3000; k++) waited += look(k / 30 % 2 ? snow : shapes, 1) == SIDE_POOR;
    CHECK(waited >= SIDE_SNOW_MOST_MS / 100 - 5 && waited <= SIDE_SNOW_MOST_MS / 100 + 60);
    /* and a clear picture before it is waited for no longer than one that was lost */
    begin(); until(GOOD); look(GOOD, 50); side_guard_open(&g, now); waited = (int)until(shapes);
    CHECK(waited >= SIDE_FLOWN_MS && waited <= SIDE_FLOWN_MS + SIDE_LIKE_MS + 200);
    /* a weak picture that was never clear is waited for like a clear one */
    begin(); CHECK(look(with(60, 150, -84, 45), 30) == SIDE_POOR);
    CHECK(look(DARK, SIDE_GONE_MS / 100 - 1) == SIDE_NONE && until(DARK) <= SIDE_HOME_MS + 200);
    /* only a moment of something: its rest ends soon after it */
    runs_already(); CHECK(look(with(60, 150, -84, 45), 5) == SIDE_POOR);
    side_pic none = DARK; none.video = 1;
    CHECK(until(none) <= SIDE_LIKE_MS + 100);
    /* the channel gets a picture: home at once, and it is not left before it is known */
    CHECK(look(DARK, 3) == SIDE_RUNS && look(GOOD, 1) != SIDE_RUNS);
    /* a drone that was clear a moment ago: home first, as ever, also when the panel is opened then */
    begin(); until(GOOD); look(GOOD, 50); look(DARK, 1); side_guard_open(&g, now);
    CHECK(look(DARK, SIDE_GONE_MS / 100 - 5) == SIDE_NONE);
}

/* The log: when they leave, and whether they are back, in every turn without a picture, too */
static void whether_they_are_back(void)
{
    side_back b = { 0 };
    int ms = 0, homed = 0, not = 0;
    int64_t t = 5000;
#define STEP(went, waits, away) side_back_step(&b, went, waits, away, t += 100, &ms)
    CHECK(STEP(0, 0, 0) == SIDE_QUIET && STEP(1, 0, 0) == SIDE_LEFT && STEP(1, 0, 1) == SIDE_QUIET);
    CHECK(STEP(0, 0, 1) == SIDE_QUIET && STEP(0, 0, 0) == SIDE_HOMED && ms == 100 && STEP(0, 0, 0) == SIDE_QUIET);
    /* one that does not come */
    STEP(1, 0, 1); STEP(0, 0, 1);
    for (int k = 0; k < 40; k++) not += STEP(0, 0, 1) == SIDE_NOT_HOME;
    CHECK(not == 1);
    /* turns: said once that it is well */
    CHECK(STEP(1, 0, 1) == SIDE_LEFT);
    for (int turn = 0; turn < 5; turn++) {
        for (int k = 0; k < 12; k++) homed += STEP(0, 1, 0) == SIDE_HOMED;
        for (int k = 0; k < 10; k++) CHECK(STEP(1, 0, 1) == SIDE_QUIET);
    }
    CHECK(homed == 1);
    /* a turn at home that they did not come home in: said when it is over */
    for (int turn = 0; turn < 2; turn++) {
        for (int k = 0; k < 12; k++) CHECK(STEP(0, 1, 1) == SIDE_QUIET);
        CHECK(STEP(1, 0, 1) == SIDE_NOT_HOME && STEP(1, 0, 1) == SIDE_QUIET);
    }
    /* the panel closes */
    CHECK(STEP(0, 0, 1) == SIDE_QUIET && STEP(0, 0, 0) == SIDE_HOMED);
}

int main(void)
{
    whether_they_are_back();
    a_clear_picture(); too_weak_to_begin(); worse_while_they_are_away(); a_strong_signal(); no_picture(); looking_for_a_channel();
    puts(fails ? "failed" : "ok");
    return fails != 0;
}
