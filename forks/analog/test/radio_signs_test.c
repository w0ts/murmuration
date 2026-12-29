/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* radio_signs.h: the text for the home screen, and who draws the strip when that one works, starts late, hangs or ends. */
#include <assert.h>
#include <fcntl.h>
#include <unistd.h>
#define RADIO_ROOT "."
#define RADIO_HOME_DIR "."
#include "../radio_signs.h"

#define IS(text, now) radio_strip_of(text, now)

static void texts(void) {
    char t[480];
    radio_signs s = RADIO_SIGNS_INIT;
    s.source = "analog";
    s.channel = "R5";
    radio_signs_text(t, sizeof t, &s);
    assert(!strcmp(t, "source=analog\nchannel=R5\n"));
    s.ants = 12, s.link = 3, s.db = -62, s.lost = 77, s.away = 1, s.warn[0] = "No SD card", s.note = "";
    radio_signs_text(t, sizeof t, &s);
    assert(!strcmp(t, "source=analog\nchannel=R5\nants=12\nlink=3\ndb=-62\nlost=77\naway=1\nwarn=No SD card\n"));
    s = (radio_signs)RADIO_SIGNS_INIT;
    s.each = 1, s.bars[3] = 4, s.link = 4, s.kbps = 0;
    radio_signs_text(t, sizeof t, &s);
    assert(!strcmp(t, "bars=0,0,0,4\nkbps=0\n"));
}

static void strips(void) {
    radio_strip s = IS("up=1\nbattery=1\nrecording=0\nat=1000\n", 2000);
    assert(s.fresh && s.up && s.battery && !s.recording);
    assert(!IS("up=1\nbattery=1\nat=1000\n", 1000 + RADIO_STRIP_MS).up);
    assert(!IS("up=1\nat=1000\n", 999).fresh);              /* of another start of the goggles */
    s = IS("up=0\nbattery=1\nat=1000\n", 1100);
    assert(s.fresh && !s.up && !s.battery);
    assert(!IS("", 5).fresh);
}

/* home: what the home screen holds, by a descriptor of its own, as another process */
static void owners(void) {
    const char *file = "signs-test.lock";
    const int lock = open(file, O_RDWR | O_CREAT | O_CLOEXEC, 0644), home = open(file, O_RDWR | O_CLOEXEC);
    assert(lock >= 0 && home >= 0);
    const radio_strip none = { 0 }, asks = { .fresh = 1 }, up = { .fresh = 1, .up = 1 };

    radio_card c = { 0 };                                   /* no home screen: at once */
    assert(radio_card_step(&c, lock, &none, 0, 0, 1000) == 1 && c.held);
    assert(flock(home, LOCK_EX | LOCK_NB) < 0);
    assert(radio_card_step(&c, lock, &none, 0, 1, 1200) == 0 && !c.held);   /* the camera view */
    assert(radio_card_step(&c, lock, &none, 0, 0, 1400) == 1);
    (void)flock(lock, LOCK_UN);

    c = (radio_card){ 0 };                                  /* it comes in time, and never do two draw */
    assert(radio_card_step(&c, lock, &none, 1, 0, 1000) == 0 && radio_card_step(&c, lock, &asks, 1, 0, 1200) == 0);
    assert(flock(home, LOCK_EX | LOCK_NB) == 0);
    assert(radio_card_step(&c, lock, &up, 1, 0, 1400) == 0);
    /* it hangs, with the lock: ours is drawn all the same, and is hidden again when it goes on */
    assert(radio_card_step(&c, lock, &none, 1, 0, 9000) == 1 && !c.held);
    assert(radio_card_step(&c, lock, &up, 1, 0, 9200) == 0);
    /* it ends: ours at once, now with the lock */
    (void)flock(home, LOCK_UN);
    assert(radio_card_step(&c, lock, &none, 1, 0, 12000) == 1 && c.held);
    /* it is back and asks: it can have it at once */
    assert(radio_card_step(&c, lock, &asks, 1, 0, 12200) == 0 && !c.held);
    assert(flock(home, LOCK_EX | LOCK_NB) == 0 && flock(home, LOCK_UN) == 0);
    /* it asks and never takes it: ours, and it gets another turn only after a while */
    assert(radio_card_step(&c, lock, &asks, 1, 0, 12200 + RADIO_CARD_FREE_MS) == 1 && c.held);
    assert(radio_card_step(&c, lock, &asks, 1, 0, 12200 + RADIO_CARD_FREE_MS + 5000) == 1);
    assert(radio_card_step(&c, lock, &asks, 1, 0, 12200 + RADIO_CARD_FREE_MS + RADIO_CARD_AGAIN_MS) == 0);
    /* somebody who works has the lock and has not drawn yet: not over it */
    assert(flock(home, LOCK_EX | LOCK_NB) == 0);
    assert(radio_card_step(&c, lock, &asks, 1, 0, 40000) == 0);
    close(home), close(lock), unlink(file);
}

int main(void) {
    texts();
    strips();
    owners();
    puts("radio_signs: ok");
    return 0;
}
