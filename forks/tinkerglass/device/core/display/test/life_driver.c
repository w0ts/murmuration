/* Host driver for tg_life.h: core.display's look at a program's sign of life, with made-up rounds and a made-up /proc.
 * argv: steps. rN: N rounds of 20 ms; j: one round after 10 s; b: it counts; p<ms>: it promises; s<state>: its state in /proc;
 * c<ms>: its processor time grows by so much a round; n: /proc cannot be read; o: another program, same number.
 * Prints the quiet time in ms at which it first counts as hung, or "alive". SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>

#include "tg_life.h"

int main(int argc, char **argv) {
    life_proc p;
    /* a name with spaces and brackets must not shift the fields */
    assert(life_parse("812 (home) S (x) R 1 812 812 0 -1 4194560 900 0 0 0 150 50 0 0 20 0 3 0 77123 1 2", 100, &p) == 0);
    assert(p.state == 'R' && p.cpu_ms == 2000 && p.start == 77123);
    assert(life_parse("812 (home", 100, &p) < 0 && life_parse("812 (home) S 1 2", 100, &p) < 0 && life_parse("", 100, &p) < 0);

    /* what lies in the file: read whole or not at all, and nonsense is nobody */
    char name[] = "/tmp/life-XXXXXX";
    const int fd = mkstemp(name);
    tg_life r = { .magic = TG_LIFE_MAGIC, .beat = 1, .start = 77123, .pid = 812 }, got;
    assert(fd >= 0 && unlink(name) == 0 && life_at(fd, 64, &got) < 0);
    assert(pwrite(fd, &r, sizeof r, 64) == (ssize_t)sizeof r && life_at(fd, 64, &got) == 0 && got.pid == 812);
    assert(ftruncate(fd, 64 + (off_t)sizeof r - 1) == 0 && life_at(fd, 64, &got) < 0);
    const tg_life wrong[] = { { .magic = 1, .start = 1, .pid = 812 }, { .magic = TG_LIFE_MAGIC, .start = 1, .pid = 1 }, { .magic = TG_LIFE_MAGIC, .start = 1, .pid = -1 }, { .magic = TG_LIFE_MAGIC, .pid = 812 } };
    for (size_t i = 0; i < sizeof wrong / sizeof wrong[0]; i++) assert(pwrite(fd, &wrong[i], sizeof r, 64) == (ssize_t)sizeof r && life_at(fd, 64, &got) < 0);
    close(fd);

    /* the second thread: for one that stands still until LIFE_STILL_MS, for one that waits for the storage or its turn longer. Both
     * halves run over without touching what the other means */
    const struct { char state; long cpu; int64_t ends; } waits[] = { { 'S', 0, LIFE_STILL_MS }, { 'R', 250, LIFE_STILL_MS }, { 'D', 0, 0 }, { 'R', 20, 0 }, { 0, 0, LIFE_STILL_MS } };
    for (size_t i = 0; i < sizeof waits / sizeof waits[0]; i++) {
        tg_life a = { .beat = 0xffffffffu };
        life_first f = { .at = 0 };
        life_proc of = { waits[i].state, 1, 0 };
        int64_t t = 0, ended = 0;
        assert(life_aside(&a, &f, waits[i].state ? &of : NULL, t) && (a.beat & LIFE_DRAWN) == LIFE_DRAWN);
        while (!ended && t < 20000) {
            t += LIFE_ASIDE_MS;
            of.cpu_ms += waits[i].cpu;
            if (!life_aside(&a, &f, waits[i].state ? &of : NULL, t)) ended = t;
        }
        assert(ended == waits[i].ends && (a.beat & LIFE_DRAWN) == LIFE_DRAWN);
        life_beat(&a);
        assert(life_aside(&a, &f, NULL, t + LIFE_ASIDE_MS) && (a.beat & LIFE_DRAWN) == 0);
    }

    /* over a receiver's picture. busy: every so many rounds it waits for the storage */
    const struct { char state; int busy; uint32_t promise; long at; } sleeps[] = { { 'S', 0, 0, 1500 }, { 'T', 0, 0, 1500 }, { 'S', 0, 4000, 4000 }, { 'S', 10, 0, 0 }, { 'D', 0, 0, 0 }, { 'R', 0, 0, 0 }, { 0, 0, 0, 0 } };
    for (size_t i = 0; i < sizeof sleeps / sizeof sleeps[0]; i++) {
        const tg_life a = { .magic = TG_LIFE_MAGIC, .beat = 1, .start = 5, .pid = 9, .promise_ms = sleeps[i].promise };
        life_watch d = { .at = 0 };
        long asleep = 0, at = 0;
        for (int n = 1; n < 400 && !at; n++) {
            const life_proc of = { sleeps[i].busy && n % sleeps[i].busy == 0 ? 'D' : sleeps[i].state, 5, 0 };
            life_round(&d, &a, n * 20);
            if (life_asleep(&d, sleeps[i].state ? &of : NULL, 20, &asleep)) at = d.quiet_ms;
        }
        assert(at == sleeps[i].at);
    }

    tg_life l = { .magic = TG_LIFE_MAGIC, .beat = 1, .start = 77123, .pid = 812 };
    life_watch w = { .at = 1000 };
    int64_t now = 1000;
    long cpu = 0;
    int readable = 1;
    p = (life_proc){ 'S', 77123, 0 };
    for (int a = 1; a < argc; a++) {
        const long v = strtol(argv[a] + 1, NULL, 10);
        long rounds = 0;
        int step = 20;
        switch (argv[a][0]) {
        case 'r': rounds = v; break;
        case 'j': rounds = 1; step = 10000; break;
        case 'b': l.beat++; break;
        case 'p': life_promise(&l, (int)v); break;
        case 's': p.state = argv[a][1]; break;
        case 'c': cpu = v; break;
        case 'n': readable = 0; break;
        case 'o': l.start++; break;
        default: return 2;
        }
        for (; rounds > 0; rounds--) {
            now += step;
            p.cpu_ms += cpu;
            if (life_round(&w, &l, now) >= LIFE_LOOK_MS && life_hung(&w, readable ? &p : NULL)) { printf("%ld\n", w.quiet_ms); return 0; }
        }
    }
    puts("alive");
    return 0;
}
