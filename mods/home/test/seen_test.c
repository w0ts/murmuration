/* What DJI's link says, and the id of the aircraft on it. What Home makes of an id: rust/home/src/seen.rs. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>

#include "dji_id.h"
#include "dji_say.h"
#include "ground.h"
#include "status.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

/* linked, lost, armed: and what each means for the radio */
static ground of(const dji_track *t, int lost_ok) {
    const dji_status s = { .linked = t->linked, .armed = t->armed, .lost = t->lost };
    return ground_of(&s, lost_ok);
}

/* An aircraft flies, lands, is disarmed for `calm` ms, and its link ends */
static dji_track flight(dji_track t, int64_t *now, int calm) {
    t = dji_track_step(t, 1, 1, *now += 1000);
    for (int ms = 0; ms <= calm; ms += 250) t = dji_track_step(t, 1, 0, *now += 250);
    return dji_track_step(t, 0, 0, *now += 250);
}

static void every_loss(void) {
    int64_t now = 100000;
    dji_track t = dji_track_step((dji_track){ .linked = -1, .armed = -1 }, 0, 0, now);
    CHECK(of(&t, 0) == GROUND_FREE);                                            /* none was ever there: not asked */
    t = flight(t, &now, 60000);                                                 /* landed, switched off a minute later */
    const int one = t.lost;
    CHECK(t.armed == -1 && of(&t, 0) == GROUND_LOST);
    for (int i = 0; i < 5000; i++) { t = dji_track_step(t, 0, 0, now += 250); CHECK(t.lost == one); }
    CHECK(of(&t, one) == GROUND_FREE);                                          /* one question, and none after the answer */
    t = dji_track_step(t, -1, 0, now += 250);
    t = dji_track_step(t, 0, 0, now += 250);
    CHECK(of(&t, one) == GROUND_FREE);                                          /* DJI's UI was silent for a moment */

    dji_track again = dji_track_again(0, t.lost, t.losses, 0, 0);                               /* DJI's UI starts again: the same loss */
    CHECK(of(&again, one) == GROUND_UNKNOWN);
    again = dji_track_step(again, 0, 0, now += 250);
    CHECK(of(&again, one) == GROUND_FREE && of(&again, 0) == GROUND_LOST);
    t = flight(again, &now, 60000);                                             /* another aircraft: its own question */
    const int two = t.lost;
    CHECK(two != one && of(&t, one) == GROUND_LOST && of(&t, two) == GROUND_FREE);
    t = dji_track_step(dji_track_again(1, 0, 0, 0, 0), 0, 0, now += 250);                /* it started again beside a linked one, which is gone */
    CHECK(of(&t, 0) == GROUND_LOST);
    t = dji_track_step(dji_track_again(1, two, two, 0, 0), 0, 0, now += 250);
    CHECK(of(&t, two) == GROUND_LOST);                                          /* and the old answer is not about that */
    t = dji_track_step(dji_track_again(0, 0, 0, 0, 0), 0, 0, now += 250);
    CHECK(of(&t, 0) == GROUND_FREE);

    /* a new loss after a restart beside a linked aircraft never gets a number that was answered: linked, nothing lost now, one before */
    t = dji_track_step(dji_track_again(1, 0, 1, 0, 0), 0, 0, now += 250);
    CHECK(t.lost == 2 && of(&t, 1) == GROUND_LOST);

    /* one lost in the air, never answered for; the next one is switched off after landing: that is asked about */
    t = dji_track_step(t, 1, 1, now += 1000);
    t = dji_track_step(t, 0, 0, now += 250);
    const int first = t.lost;
    t = flight(t, &now, 60000);
    CHECK(t.lost != first && of(&t, first) == GROUND_LOST);
}

/* ---- how long a lost one is asked about ---- */

enum { O4 = 140, AVATA = 152 };

static dji_track look(dji_track t, int linked, int type, int hears, int answered, int64_t *now, int ms) {
    for (int i = 0; i < ms; i += 250) { *now += 250; t = dji_track_wait(dji_track_step(t, linked, 0, *now), type, hears, answered, *now); }
    return t;
}

static dji_track switched_off(int type, int64_t *now) {
    dji_track t = look(dji_track_again(0, 0, 0, 0, 0), 0, type, 1, 0, now, 1000);
    t = look(t, 1, type, 0, 0, now, 5000);
    return look(t, 0, type, 1, 0, now, 250);
}

static void waits(void) {
    static const int UNITS[] = { 124, 140, 141 }, OTHERS[] = { 0, 152, 159, 182, 158, 289, 120, 126, 999 };
    int64_t now = 100000;
    dji_track t, u;
    for (size_t i = 0; i < 3; i++) {
        t = switched_off(UNITS[i], &now);
        CHECK(t.lost == 1 && look(t, 0, UNITS[i], 1, 0, &now, DJI_GONE_MS - 500).lost == 1);
        u = look(t, 0, UNITS[i], 1, 0, &now, DJI_GONE_MS);
        CHECK(u.lost == 1);                                                     /* the clock went on without anybody listening: again from the start */
        u = look(u, 0, UNITS[i], 1, 0, &now, 500);
        CHECK(u.lost == 0 && u.losses == 1);
    }
    for (size_t i = 0; i < sizeof OTHERS / sizeof *OTHERS; i++) {
        t = look(switched_off(OTHERS[i], &now), 0, OTHERS[i], 1, 0, &now, 3600000);
        CHECK(t.lost == 1 && t.owes == 1);                                      /* it may be flying home; an hour later, too */
        t = look(t, 0, OTHERS[i], 1, 1, &now, 1000);
        CHECK(t.lost == 1 && !t.owes);                                          /* answered: Home compares the number */
    }
    t = look(switched_off(O4, &now), 0, AVATA, 1, 0, &now, DJI_GONE_MS + 1000);
    CHECK(t.lost == 0);                                                         /* another type chosen after the loss is no news about it */
    t = look(look(switched_off(AVATA, &now), 0, O4, 1, 0, &now, DJI_GONE_MS), 0, O4, 1, 0, &now, DJI_GONE_MS);
    CHECK(t.lost == 1);
    t = look(look(switched_off(O4, &now), 1, AVATA, 0, 0, &now, 1000), 1, O4, 0, 0, &now, 1000);
    CHECK(look(t, 0, O4, 1, 0, &now, 3600000).lost == 2);                       /* chosen anew while one was linked */

    t = look(look(switched_off(O4, &now), 0, O4, 1, 0, &now, DJI_GONE_MS - 1000), 0, O4, 0, 0, &now, 250);
    CHECK(look(t, 0, O4, 1, 0, &now, DJI_GONE_MS - 500).lost == 1);             /* the radio was silent for a moment: it may have come and gone */
    CHECK(look(switched_off(O4, &now), 0, O4, 0, 0, &now, 3600000).lost == 1);  /* silent all the time */
    t = look(look(switched_off(O4, &now), 0, O4, 1, 0, &now, DJI_GONE_MS - 1000), -1, O4, 1, 0, &now, 1000);
    CHECK(look(t, 0, O4, 1, 0, &now, DJI_GONE_MS - 500).lost == 1);             /* DJI's UI did not go round */
    t = look(switched_off(O4, &now), 0, O4, 1, 0, &now, 1000);
    now += 3600000;                                                             /* the goggles slept for an hour */
    CHECK(look(t, 0, O4, 1, 0, &now, DJI_GONE_MS - 500).lost == 1);
    t = look(switched_off(O4, &now), 0, O4, 1, 0, &now, 1000);
    now -= 3600000;                                                             /* a clock that goes back */
    CHECK(look(t, 0, O4, 1, 0, &now, DJI_GONE_MS - 500).lost == 1);

    t = look(switched_off(O4, &now), 0, O4, 1, 0, &now, DJI_GONE_MS - 1000);
    t = look(dji_track_again(0, t.lost, t.losses, t.unit, t.owes), 0, O4, 1, 0, &now, DJI_GONE_MS - 500);
    CHECK(t.lost == 1 && look(t, 0, O4, 1, 0, &now, 1000).lost == 0);           /* DJI's UI started again: from the start */
    CHECK(look(dji_track_again(1, 0, 1, 1, 0), 0, O4, 1, 0, &now, DJI_GONE_MS + 1000).lost == 0);
    CHECK(look(dji_track_again(1, 0, 1, 0, 0), 0, O4, 1, 0, &now, 3600000).lost == 2);
    CHECK(look(dji_track_again(0, 1, 1, 0, 0), 0, O4, 1, 0, &now, 3600000).lost == 1);      /* the file does not say what it was */

    /* asked; an armed one comes and goes while the radio is silent; its late "on" comes in the next link. The answer is not about that */
    t = switched_off(O4, &now);
    const int asked = t.losses;
    t = look(look(look(t, 0, O4, 1, 0, &now, DJI_GONE_MS - 1000), 0, O4, 0, 0, &now, 3000), 1, O4, 0, 0, &now, 1000);
    now += 250;
    t = dji_track_wait(dji_track_step(t, 1, 1, now), O4, 0, 0, now);
    CHECK(t.armed == 1 && of(&t, asked) == GROUND_LINKED);
    t = look(t, 0, O4, 1, asked, &now, 1000);
    CHECK(t.armed == 1 && of(&t, asked) == GROUND_LOST);
    CHECK(look(t, 0, O4, 1, asked, &now, DJI_GONE_MS - 2000).lost == asked + 1);

    /* a drone; O4 is chosen while DJI's screen still says connected; the screen stands still, and says connected once more */
    t = look(look(switched_off(AVATA, &now), 1, AVATA, 0, 0, &now, 1000), 1, O4, 0, 0, &now, 500);
    t = look(look(look(t, -1, O4, 0, 0, &now, 500), 1, O4, 0, 0, &now, 500), 0, O4, 1, 0, &now, 3600000);
    CHECK(t.lost == 3 && t.owes == 2);

    /* the same with a restart, and the first look says connected */
    t = look(look(dji_track_again(1, 0, 1, 0, 0), 1, O4, 0, 0, &now, 500), 0, O4, 1, 0, &now, 3600000);
    CHECK(t.lost == 3 && t.owes == 2);

    /* a drone flies home, and an air unit is on and off meanwhile */
    t = look(look(switched_off(AVATA, &now), 1, O4, 0, 0, &now, 5000), 0, O4, 1, 0, &now, 3600000);
    CHECK(t.lost == 2 && t.owes == 1 && t.unit);
    t = look(dji_track_again(0, t.lost, t.losses, t.unit, t.owes), 0, O4, 1, 0, &now, 3600000);
    CHECK(t.lost == 2);                                                         /* also after a restart */
    CHECK(look(t, 0, O4, 1, 2, &now, DJI_GONE_MS + 1000).lost == 0);            /* "all are disarmed" */
}

/* ---- every sequence of up to 7 things that can happen, beside what is TRUE: each loss has a name of its own, only a "yes" to a
 * question that was asked after a loss is about it, and only time in which DJI's radio listened makes an air unit gone ---- */

typedef struct {
    dji_track t;
    int64_t now;
    int runs, lost_ok, good_for, asks, why, asked;                  /* as Home has them (ui/receive.c) */
    int real, last, answered, asked_last;                           /* the truth: linked; the last loss, up to which one it is answered */
    int taken;                                                      /* the present link was answered for: our own taking ends it */
    int silent, shown, type, craft;                                 /* DJI's radio does not answer; what it said last; the chosen type, and what is really on */
    int is_drone, drone_last, listened;                             /* the present link has, or had, a drone; its last loss; since the last loss or silence */
} life;

static dji_status says(const life *l) {
    char text[DJI_SAY_MOST];
    dji_say(text, sizeof text, "b1", 77, &l->t, 152, 60, "");
    return dji_parse(text, "b1");
}

static ground asks(const life *l) { const dji_status s = says(l); return ground_of(&s, l->lost_ok); }

static void loss(life *l, int is_ours) {
    l->last++;
    if (l->is_drone) l->drone_last = l->last;
    if (is_ours && l->taken) l->answered = l->last;
    l->shown = l->taken = l->is_drone = l->listened = 0;
}

static void pass(life *l, int ms) {
    for (int i = 0; i < ms; i += 250) {
        const int is_heard = !l->silent && !l->runs;
        if (!l->silent) {
            if (l->shown && !l->real) loss(l, 0);
            l->shown = l->real;
        }
        if (l->shown && l->real && l->craft == AVATA) l->is_drone = 1;
        l->listened = is_heard && !l->shown ? l->listened + 250 : 0;
        l->now += 250;
        l->t = dji_track_wait(dji_track_step(l->t, l->shown, 0, l->now), l->type, is_heard && !l->shown, l->lost_ok, l->now);
        if (l->listened > DJI_GONE_MS && l->drone_last <= l->answered) l->answered = l->last;      /* gone: as good as answered */
    }
}

/* DJI's UI does not go round, or starts again: nobody knows whether the linked one is still the same. If it is, it is still a drone */
static void doubt(life *l) {
    const int was = l->is_drone, there = l->shown;
    if (there) loss(l, 0);
    l->is_drone = was;
    l->shown = there && l->real;
    l->listened = 0;
}

static int live(life *l, char what) {
    const dji_status s = says(l);
    switch (what) {
    case 'L': case 'N': if (l->real || l->runs) return 0; l->real = 1; l->type = l->craft = what == 'L' ? O4 : AVATA; break;
    case 'G': if (!l->real) return 0; l->real = 0; break;
    case 'X': if (l->runs) return 0; l->silent = !l->silent; break;
    case 'w': case 'W': pass(l, what == 'w' ? 20000 : 31000); return 1;
    case 'R':                                                       /* DJI's UI starts again; what it wrote is there */
        l->t = dji_track_again(s.linked, s.lost, s.losses, l->t.unit, l->t.owes);
        doubt(l);
        break;
    case 'T': if (!l->shown) return 0; l->type = l->type == O4 ? AVATA : O4; break;      /* another one is chosen while it is linked */
    case 'Z':
        for (int i = 0; i < 2; i++) { l->now += 250; l->t = dji_track_wait(dji_track_step(l->t, -1, 0, l->now), l->type, 0, l->lost_ok, l->now); }
        doubt(l);
        break;
    case 'Q': if (l->runs || asks(l) == GROUND_FREE) return 0; l->asks = 1; l->why = asks(l); l->asked = s.losses; l->asked_last = l->last; l->taken = l->shown; return 1;
    case 'Y':                                                       /* "All are disarmed": the receiver starts */
        if (!l->asks) return 0;
        l->asks = 0;
        if (asks(l) == GROUND_FREE) return live(l, 'S');            /* its time is over meanwhile */
        if (s.losses != l->asked || (int)asks(l) != l->why) return live(l, 'Q');     /* it changed since the question: asked anew */
        if (l->why == GROUND_LOST) l->lost_ok = l->asked;
        l->good_for = ground_good_for((ground)l->why, l->asked);
        if (l->asked_last > l->answered) l->answered = l->asked_last;
        if (l->shown) loss(l, 1);
        l->real = l->silent = 0;
        l->runs = 1;
        break;
    case 'S': if (l->runs || asks(l) != GROUND_FREE) return 0; l->runs = 1; l->real = l->silent = l->good_for = 0; break;
    case 'O': if (!l->runs) return 0; l->runs = 0; break;
    }
    pass(l, 750);
    if (what == 'O') { l->lost_ok = ground_after(l->lost_ok, l->good_for, says(l).lost); l->good_for = 0; }
    return 1;
}

static long g_lives;
static void every_life(const life *from, int depth, char *path) {
    for (const char *w = "LNGXwWRTZQYSO"; *w; w++) {
        life l = *from;
        const size_t n = strlen(path);
        if (!live(&l, *w)) continue;
        path[n] = *w; path[n + 1] = 0;
        g_lives++;
        if (!l.runs) {
            const ground g = asks(&l);
            const int must = l.shown || l.last > l.answered;
            if (must && g == GROUND_FREE) { g_bad++; printf("not asked: %s\n", path); }
            if (!l.real && !l.shown && l.last == l.answered && g != GROUND_FREE && !strpbrk(path, "RXTZ")) { g_bad++; printf("asked again: %s\n", path); }
        }
        if (depth > 1 && g_bad < 20) every_life(&l, depth - 1, path);
        path[n] = 0;
    }
}

static void lives(void) {
    char path[16] = "";
    life none = { .t = dji_track_again(0, 0, 0, 0, 0), .now = 1000 };
    pass(&none, 1000);
    every_life(&none, 7, path);
    CHECK(g_lives > 100000);
    printf("%ld lives\n", g_lives);
}

/* The answer as a file: Home after a restart and fpvOS read it */
static void answers(const char *dir) {
    char path[512];
    snprintf(path, sizeof path, "%s/answered", dir);
    CHECK(ground_load(path, "b1") == 0);
    CHECK(ground_keep(path, "b1", 7) == 0 && ground_load(path, "b1") == 7);
    CHECK(ground_load(path, "b2") == 0 && ground_load(path, "") == 0);          /* another power-on */
    static const char *const BAD[] = { "", "boot=b1\n", "boot=b1\nlost=\n", "boot=b1\nlost=7x\n", "boot=b1\nlost=-7\n", "lost=7\n", "boot=b1\nlost=99999999999\n" };
    for (size_t i = 0; i < sizeof BAD / sizeof *BAD; i++) {
        FILE *f = fopen(path, "w");
        CHECK(f && fputs(BAD[i], f) >= 0);
        if (f) (void)fclose(f);
        CHECK(ground_load(path, "b1") == 0);
    }
    CHECK(ground_keep("/no/such/folder/answered", "b1", 7) != 0);
    CHECK(ground_good_for(GROUND_FREE, 3) == 0);                                /* nothing was asked: good for nothing */
    CHECK(ground_good_for(GROUND_LOST, 3) == 3 && ground_good_for(GROUND_LINKED, 3) == 4 && ground_good_for(GROUND_UNKNOWN, 3) == 4);
}

static void links(void) {
    const dji_track fresh = { .linked = -1, .armed = -1 };
    dji_track t = dji_track_step(fresh, -1, 0, 0);
    CHECK(of(&t, 0) == GROUND_UNKNOWN && t.armed == -1);
    t = dji_track_step(t, 0, 0, 100);
    CHECK(of(&t, 0) == GROUND_FREE && t.lost == 0);                             /* nothing was ever there */
    t = dji_track_step(t, 1, 0, 1000);
    CHECK(of(&t, 0) == GROUND_LINKED && t.armed == -1);                         /* "motors off", but nobody may have reported yet */
    t = dji_track_step(t, 1, 0, 60000);
    CHECK(t.armed == -1);                                                       /* and time does not make it so */
    dji_track gone = dji_track_step(t, 0, 0, 61000);
    CHECK(of(&gone, 0) == GROUND_LOST && gone.armed == -1);
    CHECK(of(&gone, gone.lost) == GROUND_FREE);                                 /* the user answered for this loss */
    gone = dji_track_step(dji_track_step(gone, 1, 0, 62000), 0, 0, 63000);
    CHECK(of(&gone, 1) == GROUND_LOST);                                         /* but not for the next one */

    t = dji_track_step(t, 1, 1, 70000);
    CHECK(t.armed == 1 && of(&t, 0) == GROUND_LINKED);
    gone = dji_track_step(t, 0, 0, 70250);
    CHECK(gone.armed == 1 && of(&gone, 0) == GROUND_LOST);                      /* lost in flight: armed for a while, then not known */
    gone = dji_track_step(gone, 0, 0, 80100);
    CHECK(gone.armed == -1 && of(&gone, 0) == GROUND_LOST);
    t = dji_track_step(t, 1, 0, 71000);
    CHECK(t.armed == -1);                                                       /* off for a moment only */
    gone = dji_track_step(t, 0, 0, 72000);
    CHECK(of(&gone, 0) == GROUND_LOST);
    t = dji_track_step(t, 1, 0, 81000);
    CHECK(t.armed == -1 && of(&t, 0) == GROUND_LINKED);                         /* its "motors off" may be an old one: never "disarmed" */
    gone = dji_track_step(t, 0, 0, 82000);
    CHECK(of(&gone, 0) == GROUND_LOST);   /* switched off after landing: that it is disarmed is not proven */
    t = dji_track_step(gone, 1, 0, 83000);
    CHECK(t.armed == -1);                                                       /* another link: it has to report again */
    t = dji_track_step(t, -1, 0, 84000);
    CHECK(of(&t, 0) == GROUND_UNKNOWN && t.lost);                               /* DJI's UI stopped answering while it was linked */
    t = dji_track_step(t, 0, 0, 85000);
    CHECK(of(&t, 0) == GROUND_LOST);

    every_loss();
    char s[96];
    CHECK(!strcmp(ground_title(GROUND_LINKED, "Avata 2", s, sizeof s), "Avata 2 is connected"));
    CHECK(!strcmp(ground_title(GROUND_LOST, "", s, sizeof s), "A DJI aircraft lost its connection"));
}

#define SN "1581F6TEST0001ABCD"
#define SN2 "1581F6TEST0002ABCD"

static dji_sn looks(dji_sn t, int linked, const char *now, int n) { while (n--) t = dji_sn_step(t, linked, now); return t; }

static void serials(void) {
    char most[40];
    memset(most, 'A', sizeof most);
    memcpy(most, "1581", 4);
    CHECK(dji_sn_ok(SN) && !dji_sn_ok("") && !dji_sn_ok("1581F6T") && !dji_sn_ok("0000000000000000") && !dji_sn_ok("FFFFFFFFFFFFFFFF"));
    CHECK(!dji_sn_ok("1581F6 TEST0001") && !dji_sn_ok("1581F6\nid=x01") && !dji_sn_ok("1581\xff\xfe" "TEST01") && !dji_sn_ok("%s%s%s%s%s"));
    most[31] = 0;
    CHECK(dji_sn_ok(most));
    most[31] = 'A';
    CHECK(!dji_sn_ok(most));                                                    /* no end */

    dji_sn t = looks((dji_sn){ 0 }, 1, "", 20);
    CHECK(!t.known);                                                            /* linked, the number is still to come */
    t = dji_sn_step(t, 1, SN);
    CHECK(!t.known);                                                            /* DJI may be writing it now */
    t = dji_sn_step(t, 1, SN);
    CHECK(t.known && !strcmp(t.was, SN));
    CHECK(!dji_sn_step(t, 1, "").known && !dji_sn_step(t, 1, SN2).known && dji_sn_step(dji_sn_step(t, 1, SN2), 1, SN2).known);
    dji_sn half = dji_sn_step(dji_sn_step((dji_sn){ 0 }, 1, "1581F6TES"), 1, SN);
    CHECK(!half.known && dji_sn_step(half, 1, SN).known);                       /* read while it was written */
    CHECK(!looks(t, 1, "????????????????", 3).known);

    dji_sn gone = dji_sn_step(t, 0, SN);                                        /* the link ends, DJI has not cleared it yet */
    CHECK(!gone.known);
    CHECK(looks(looks(gone, 0, "", 40), 1, SN2, 2).known);
    CHECK(looks(looks(gone, 0, "", 1), 1, SN, 2).known);                        /* back at once */
    dji_sn stale = looks(looks(gone, 0, "", 4), 0, SN, 20);                     /* the answer came after the aircraft had gone */
    CHECK(!looks(stale, 1, SN, 100).known);                                     /* another one links: that number is not its own */
    CHECK(looks(looks(stale, 1, SN, 5), 1, SN2, 2).known && looks(looks(stale, 1, "", 1), 1, SN, 2).known);
    CHECK(looks(looks((dji_sn){ 0 }, 0, SN, 2), 1, SN, 2).known);               /* the number was there just before the link was said */
    dji_sn mute = looks(t, -1, "", 40);
    CHECK(!mute.known && looks(mute, 1, SN, 2).known);                          /* DJI's UI did not answer for a while */

    uint8_t key[DJI_KEY_BYTES], in[15];
    for (int i = 0; i < 16; i++) key[i] = (uint8_t)i;
    for (int i = 0; i < 15; i++) in[i] = (uint8_t)i;
    CHECK(dji_sip(key, in, 15) == 0xa129ca6149be45e5u);                         /* the example of its paper */
    CHECK(dji_sip(key, in, 0) == 0x726fdb47dd0e0e31u && dji_sip(key, in, 8) == 0x93f5f5799a932462u);
    char a[DJI_ID_CAP], b[DJI_ID_CAP], c[DJI_ID_CAP], text[256];
    dji_id_of(key, SN, a);
    dji_id_of(key, SN2, b);
    key[3] ^= 1;
    dji_id_of(key, SN, c);
    CHECK(strlen(a) == 17 && a[0] == 'd' && strcmp(a, b) && strcmp(a, c) && !strstr(a, "1581"));
    dji_seen_say(text, sizeof text, "b1", a);
    char must[256];                                                             /* as seen.rs reads it */
    snprintf(must, sizeof must, "boot=b1 seq=0 source=none\nseen id=%s channel=- mhz=0 dbm=- age_ms=0 state=busy name=\nend=ok listened_ms=0\n", a);
    CHECK(!strcmp(text, must) && !strstr(text, SN));
    dji_seen_say(text, sizeof text, "b1", "");
    CHECK(!strcmp(text, "boot=b1 seq=0 source=none\nend=nothing listened_ms=0\n"));
}

static void secrets(const char *dir) {
    char p[300];
    uint8_t a[DJI_KEY_BYTES], b[DJI_KEY_BYTES], c[DJI_KEY_BYTES];
    struct stat st;
    snprintf(p, sizeof p, "%s/id.key", dir);
    CHECK(dji_key_load(p, a) == 0 && dji_key_load(p, b) == 0 && !memcmp(a, b, sizeof a));
    CHECK(stat(p, &st) == 0 && (st.st_mode & 0777) == 0600 && st.st_size == DJI_KEY_BYTES);
    CHECK(truncate(p, 5) == 0 && dji_key_load(p, c) == 0 && memcmp(a, c, sizeof a) && dji_key_load(p, b) == 0 && !memcmp(b, c, sizeof b));
    snprintf(p, sizeof p, "%s/none/id.key", dir);
    CHECK(dji_key_load(p, a) == -1);                                            /* it cannot be kept: no secret */
}

/* Only one that was surely armed when its link went locks anything. Seen: a drone that is linked with picture, motors off, switched off */
static void sure(void) {
    enum { MINI = 126 };
    int64_t now = 1000;
    char text[DJI_SAY_MOST];
    dji_track t = look(look(look(dji_track_again(0, 0, 0, 0, 0), 0, MINI, 1, 0, &now, 1000), 1, MINI, 0, 0, &now, 5000), 0, MINI, 1, 0, &now, 20000);
    dji_say(text, sizeof text, "b1", 77, &t, MINI, 0, "");
    CHECK(strstr(text, "linked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nunit=0\nowes=1\ntype=126\naircraft=Mini 4 Pro\n"));
    /* its motors were on when the link went */
    now += 250;
    t = dji_track_wait(dji_track_step(t, 1, 1, now), MINI, 0, 0, now);
    CHECK(t.aloft == 0);
    t = look(t, 0, MINI, 1, 0, &now, 3600000);
    CHECK(t.armed == -1 && t.lost == 2 && t.aloft == 2);
    CHECK(look(t, 0, MINI, 1, 1, &now, 500).aloft == 2);                        /* the answer to the loss before */
    CHECK(look(t, 0, MINI, 1, 2, &now, 500).aloft == 0);
    CHECK(look(t, 1, MINI, 0, 0, &now, 500).aloft == 0);                        /* the link is back */
    CHECK(look(t, -1, MINI, 0, 0, &now, 500).aloft == 2);                       /* DJI's UI stands still */
    /* DJI's UI starts again: beside an armed one, after a loss, and beside one that was not */
    CHECK(dji_track_aloft(dji_track_again(1, 0, 1, 0, 0), 1, 0).aloft == 2);
    CHECK(dji_track_aloft(dji_track_again(0, 2, 2, 0, 2), -1, 2).aloft == 2);
    CHECK(dji_track_aloft(dji_track_again(1, 0, 1, 0, 0), -1, 0).aloft == 0);
    CHECK(dji_track_aloft(dji_track_again(0, 0, 0, 0, 0), 0, 0).aloft == 0);
    /* no answer: whether one was linked at its last sure word */
    #define SAYS_WAS(t) (dji_say(text, sizeof text, "b1", 77, &(t), MINI, 0, ""), strstr(text, "was=1\n") != NULL)
    dji_track w = look(dji_track_again(0, 0, 0, 0, 0), -1, MINI, 0, 0, &now, 500);
    CHECK(!SAYS_WAS(w));                                                        /* never since power-on */
    w = look(look(w, 1, MINI, 0, 0, &now, 500), -1, MINI, 0, 0, &now, 500);
    CHECK(SAYS_WAS(w) && w.lost == 1 && !w.aloft);
    w = look(w, 0, MINI, 0, 0, &now, 500);
    CHECK(!SAYS_WAS(w));
    w = look(w, -1, MINI, 0, 0, &now, 500);
    CHECK(!SAYS_WAS(w) && w.lost == 1);                                         /* surely gone, and then no answer */
    w = dji_track_was(dji_track_again(1, 0, 1, 0, 0), 1, 0);
    CHECK(SAYS_WAS(w));                                                         /* DJI's UI starts again beside one */
    w = dji_track_was(dji_track_again(-1, 1, 1, 0, 1), -1, 1);
    CHECK(SAYS_WAS(w));
    w = dji_track_was(dji_track_again(0, 1, 1, 0, 1), 0, 0);
    CHECK(!SAYS_WAS(w));
    /* an air unit that does not come back: the loss ends, and this with it */
    now += 250;
    t = dji_track_wait(dji_track_step(dji_track_again(0, 0, 0, 0, 0), 1, 1, now), O4, 0, 0, now);
    t = look(t, 0, O4, 1, 0, &now, 1000);
    CHECK(t.lost == 1 && t.aloft == 1);
    t = look(t, 0, O4, 1, 0, &now, DJI_GONE_MS + 1000);
    CHECK(t.lost == 0 && t.aloft == 0);
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    char text[DJI_SAY_MOST];
    dji_track k = { .linked = 1, .armed = 0 };
    dji_say(text, sizeof text, "b1", 77, &k, 152, 60, "d0123456789abcdef");
    CHECK(strstr(text, "\nid=d0123456789abcdef\n") && strlen(text) < sizeof text - 1);
    const dji_status y = dji_parse(text, "b1");
    CHECK(y.linked == 1 && y.armed == 0 && y.lost == 0 && y.signal == 3 && y.pid == 77 && !strcmp(y.aircraft, "Avata 2"));
    CHECK(dji_parse(text, "b2").linked == -1 && dji_parse(text, "b2").armed == -1 && dji_parse("", "").lost == -1);
    k = (dji_track){ .linked = -1, .armed = -1, .lost = 2 };
    dji_say(text, sizeof text, "b1", 77, &k, 999, 60, "d0123456789abcdef");
    CHECK(!strstr(text, "id=d"));                                               /* not linked: nobody */
    const dji_status u = dji_parse(text, "b1");
    CHECK(u.linked == -1 && u.armed == -1 && u.lost == 2 && u.signal == -1 && !u.aircraft[0]);
    links();
    serials();
    secrets(argv[1]);
    answers(argv[1]);
    waits();
    sure();
    lives();
    CHECK(dji_bars(0) == 0 && dji_bars(1) == 1 && dji_bars(75) == 3 && dji_bars(76) == 4 && dji_bars(100) == 4);
    printf("%d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
