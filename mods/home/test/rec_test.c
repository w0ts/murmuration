/* rec_test: Record over a receiver's picture: what the receiver obeys and says (radio_rec.h), and Home's side (dvr.c); the
 * card's words; the keys of a lease (arrows.c). Built with a RADIO_ROOT of its own. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>

#include "arrows.h"
#include "dvr.h"
#include "radio_rec.h"
#include "recorder.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    if (!f || fputs(text, f) < 0 || fclose(f) != 0) { perror(path); exit(1); }
}
static int there(const char *name) { char p[400]; snprintf(p, sizeof p, RADIO_ROOT "/%s", name); return access(p, F_OK) == 0; }

static void records(void) {
    radio_rec r = { .served = 0 };
    dvr d;
    dvr_init(&d, RADIO_ROOT, "b1");
    CHECK(!radio_rec_step(&r, "analog", 0, 0) && !there(RADIO_RECORDING_FILE));
    CHECK(!dvr_look(&d, "analog", 0) && !d.known);
    CHECK(!radio_rec_step(&r, "analog", 1, 0));
    CHECK(dvr_look(&d, "analog", 0) == 1 && d.known && !d.on);
    CHECK(!dvr_look(&d, "raven", 0) || !d.known);           /* not that receiver's */
    CHECK(dvr_look(&d, "analog", 0) == 1);
    /* start */
    CHECK(dvr_ask(&d, "analog", 1, 100) == 0 && d.asked == 2);
    CHECK(!radio_rec_step(&(radio_rec){ .runs = 1 }, "raven", 1, 0));
    CHECK(radio_rec_step(&r, "analog", 1, 0) == 1);        /* one press */
    CHECK(!radio_rec_step(&r, "analog", 1, 0));             /* and only one */
    CHECK(!radio_rec_step(&r, "analog", 1, 1));
    const int64_t now = radio_rec_now();
    CHECK(dvr_look(&d, "analog", 200) == 1 && d.on && !d.asked && d.since <= now && now - d.since < 1000);
    /* it does as asked already: no press */
    CHECK(dvr_ask(&d, "analog", 1, 300) == 0 && !radio_rec_step(&r, "analog", 1, 1));
    CHECK(dvr_ask(&d, "analog", 0, 300) == 0 && radio_rec_step(&r, "analog", 1, 1) == 1);
    /* it does not stop: said once */
    CHECK(dvr_look(&d, "analog", 400) == 0 && d.asked);
    CHECK(dvr_look(&d, "analog", 300 + 5000) == -1 && !d.asked && dvr_look(&d, "analog", 6000) == 0);
    /* the picture ends: nothing is said any more, and what was asked for meanwhile does not count for the next picture */
    CHECK(!radio_rec_step(&r, "analog", 0, 1) && !there(RADIO_RECORDING_FILE));
    CHECK(dvr_ask(&d, "analog", 1, 7000) == 0 && !radio_rec_step(&r, "analog", 1, 0) && !radio_rec_step(&r, "analog", 1, 0));
    /* a Home started again goes on counting; one of another boot is not heard */
    dvr e;
    dvr_init(&e, RADIO_ROOT, "b1");
    CHECK(dvr_ask(&e, "analog", 1, 0) == 0 && e.seq == d.seq + 1 && radio_rec_step(&r, "analog", 1, 0) == 1);
    put(RADIO_ROOT "/" RADIO_RECORD_FILE, "boot=b0\nseq=99\nsource=analog\non=1\n");
    CHECK(!radio_rec_step(&r, "analog", 1, 0));
    put(RADIO_ROOT "/" RADIO_RECORD_FILE, "boot=b1\nseq=99\nsource=analog\n");       /* cut short */
    CHECK(!radio_rec_step(&r, "analog", 1, 0));
}

/* Home's recorder says why (recorder.h): at once, once, and only for this receiver in this boot */
static void why(void) {
    dvr d;
    dvr_init(&d, RADIO_ROOT, "b1");
    put(RADIO_ROOT "/" RADIO_RECORDING_FILE, "boot=b1\nsource=fpvos\non=0\nsince=5\n");
    CHECK(dvr_look(&d, "fpvos", 0) == 1 && dvr_ask(&d, "fpvos", 1, 100) == 0);
    CHECK(dvr_look(&d, "fpvos", 200) == 0 && d.asked);
    put(RADIO_ROOT "/" RADIO_RECORD_WHY_FILE, "boot=b1\nsource=fpvos\nwhy=There is no card in the goggles\n");
    CHECK(dvr_look(&d, "fpvos", 300) == -1 && !d.asked && !strcmp(d.why, "There is no card in the goggles"));
    d.why[0] = 0;
    CHECK(dvr_look(&d, "fpvos", 400) == 0 && !d.why[0] && !there(RADIO_RECORD_WHY_FILE));
    put(RADIO_ROOT "/" RADIO_RECORD_WHY_FILE, "boot=b1\nsource=fpvos\nwhy=The recording ended: the card is full\n");      /* nobody asked */
    CHECK(dvr_look(&d, "fpvos", 500) == 1 && d.why[0] && !d.asked);
    d.why[0] = 0;
    put(RADIO_ROOT "/" RADIO_RECORD_WHY_FILE, "boot=b0\nsource=fpvos\nwhy=x\n");
    CHECK(dvr_look(&d, "fpvos", 600) == 0 && !d.why[0]);
    put(RADIO_ROOT "/" RADIO_RECORD_WHY_FILE, "boot=b1\nsource=analog\nwhy=x\n");
    CHECK(dvr_look(&d, "fpvos", 700) == 0 && !d.why[0]);
    (void)unlink(RADIO_ROOT "/" RADIO_RECORD_WHY_FILE);
}

static void says(void) {
    CHECK(card_free("/no/such/card") == -1 && card_free("") == -1 && card_free(RADIO_ROOT "/DCIM") > 0);
}

int main(void) {
    (void)mkdir(RADIO_ROOT, 0755); (void)mkdir(RADIO_ROOT "/run", 0755); (void)mkdir(RADIO_ROOT "/run/radio", 0755);
    put(RADIO_BOOT_ID, "b1\n");
    records();
    why();
    says();
    CHECK(arrows_claimed("4711 alpha=255 keys=108,103,105     \n", 103) && arrows_claimed("4711 alpha=000 keys=108,103,105\n", 105));
    CHECK(!arrows_claimed("103 alpha=255 keys=108\n", 103) && !arrows_claimed("4711 alpha=255\n", 103) && !arrows_claimed("4711 alpha=255 keys=\n", 0));
    CHECK(!arrows_claimed("4711 alpha=255 keys=1031,10\n", 103));
    printf("rec: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
