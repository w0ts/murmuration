/*
 * ask.c with a made-up UI of DJI's (ask_lib.c): what waits while a receiver has the radio, and that it is done once afterwards.
 * On Linux only, as these replace functions of a library (ask.sh).   ask_test <root>, the same as RADIO_ROOT
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <stdarg.h>
#include <sys/file.h>
#include <sys/stat.h>

#include "ask.h"
#include "radio_ask.h"
#include "radio_obey.h"
#include "tg_request.h"

extern int question, type_set, type_sets, ops[16], nops, triggers;
void ui_reset(void);
void ui_press_tile(int i);
void ui_answer(int yes);
void ui_pair(int op);
void ui_shorter(void);
int ui_button(void);
int ui_key(int key, int down);
int ui_touch(int down);
void ui_closes(int how);
extern int keys, touches, closed;

static int bad, all;
#define CHECK(x) do { all++; if (!(x)) { bad++; printf("%s:%d: %s\n", __func__, __LINE__, #x); } } while (0)
#define IN(name) RADIO_ROOT "/" name
static int64_t now = 1000;
static int receiver = -1;

static void logs(char level, const char *mod, const char *fmt, ...) { (void)level; (void)mod; (void)fmt; }
static void put(const char *path, const char *text) { FILE *f = fopen(path, "w"); if (!f || fputs(text, f) < 0 || fclose(f)) { perror(path); exit(2); } }
static void want(const char *source) {
    const radio_want w = { .seq = 5, .up = 1, .mhz = 5806, .channel = "R5" };
    radio_want n = w;
    snprintf(n.source, sizeof n.source, "%s", source);
    if (radio_want_store(IN(RADIO_WANT_FILE), "boot-1", &n)) exit(2);
}
static void receiver_starts(void) {
    want("analog");
    receiver = open(IN("data/analog/service.lock"), O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (receiver < 0 || flock(receiver, LOCK_EX | LOCK_NB)) exit(2);
}
static void receiver_ends(void) { want(RADIO_NONE); if (receiver >= 0) close(receiver); receiver = -1; }
static void (*posted)(void *);
static void *posted_arg;
static int posts, queue_full;
static int post(void (*fn)(void *), void *arg) { if (queue_full) return -1; posted = fn; posted_arg = arg; posts++; return 0; }
static void signals(void) { void (*fn)(void *) = posted; posted = NULL; if (fn) fn(posted_arg); }
static void rounds(int ms) { for (int i = 0; i < ms / 250; i++) { ask_step(now += 250); signals(); } }
static const void *service(const char *name, int version) { static const tg_display_api d = { .ui_post = post }; return !strcmp(name, TG_SERVICE_DISPLAY) && version <= 2 ? &d : NULL; }
static radio_ask asked(void) { return radio_ask_load(IN(RADIO_ASK_FILE), "boot-1"); }
static void answers(int go) {
    char text[256];
    radio_ask a = asked();
    a.go = go;
    if (radio_ask_text(text, sizeof text, "boot-1", &a)) exit(2);
    put(IN(RADIO_ANSWER_FILE), text);
}
static int launches(void) { char p[4][TG_REQUEST_PATH]; const int n = tg_request_list(ASK_LAUNCH, p, 4); for (int i = 0; i < n; i++) unlink(p[i]); return n; }
static void begin(void) { receiver_ends(); rounds(500); ask_step(now += RADIO_ASK_MS); ask_step(now += RADIO_ASK_MS); ui_reset(); (void)launches(); }

static void free_radio_changes_nothing(void) {
    begin();
    ui_press_tile(2); CHECK(question && !asked().what);
    ui_answer(1); CHECK(type_set == 102);
    ui_press_tile(0); CHECK(!question);         /* the one it has: nothing, as DJI made it */
    ui_pair(1); ui_pair(2); CHECK(nops == 2);
    CHECK(ui_button() == 0 && triggers == 1);
    rounds(10000); CHECK(!asked().what && type_sets == 1 && nops == 2);
}
static void tile_waits_for_the_receiver(void) {
    begin(); receiver_starts();
    ui_press_tile(2);
    CHECK(!question && asked().what == DJI_ASK_AIRCRAFT && asked().pid == getpid());
    rounds(5000); CHECK(!question);
    receiver_ends(); rounds(5000); CHECK(!question);            /* free, but Home has not said so */
    answers(1); rounds(2750); CHECK(!question);
    rounds(500); CHECK(question && !asked().what);
    ui_answer(1); CHECK(type_set == 102);
    question = 0; rounds(20000); CHECK(!question && type_sets == 1);    /* once */
}
static void homes_word_is_not_enough(void) {
    begin(); receiver_starts(); ui_press_tile(1); want(RADIO_NONE); answers(1);        /* its lock is still held */
    rounds(10000); CHECK(!question && asked().what);
    receiver_ends(); rounds(3500); CHECK(question);
    begin(); receiver_starts(); ui_press_tile(1); want(RADIO_NONE); answers(1);
    rounds(16000); CHECK(!asked().what); receiver_ends(); rounds(10000); CHECK(!question);      /* 15 s after the go it is too late */
}
static void only_wanted_counts_too(void) {      /* it is about to start: no lock yet */
    begin(); want("fpvos"); ui_press_tile(1); CHECK(!question && asked().what);
}
static void the_current_aircraft_ends_the_receiver(void) {
    begin(); receiver_starts(); ui_press_tile(0);
    CHECK(asked().what == DJI_ASK_AIRCRAFT);
    receiver_ends(); answers(1); rounds(4000); CHECK(!question && !type_sets && !asked().what);
}
static void no_keeps_everything(void) {
    begin(); receiver_starts(); ui_press_tile(3); answers(0); rounds(1000);
    CHECK(!asked().what && access(IN(RADIO_ANSWER_FILE), F_OK) != 0);
    receiver_ends(); rounds(10000); CHECK(!question);
}
static void an_old_answer_does_not_count(void) {
    begin(); receiver_starts(); ui_press_tile(3); answers(1);
    ui_press_tile(2); receiver_ends(); rounds(10000); CHECK(!question && asked().what);
    answers(1); rounds(4000); CHECK(question); ui_answer(1); CHECK(type_set == 102);
}
static void nobody_answers(void) {
    begin(); receiver_starts(); ui_press_tile(3); rounds(RADIO_ASK_MS + 1000); CHECK(!asked().what);
    receiver_ends(); rounds(10000); CHECK(!question);
}
static void started_while_djis_question_was_open(void) {
    begin(); ui_press_tile(2); CHECK(question);
    receiver_starts(); ui_answer(0); CHECK(!asked().what);
    ui_answer(1); CHECK(!type_sets && asked().what == DJI_ASK_AIRCRAFT);
    receiver_ends(); answers(1); rounds(4000); CHECK(question); ui_answer(1); CHECK(type_set == 102);
}
static void pairing_waits(void) {
    for (int op = 1; op <= 5; op += 2) {
        begin(); receiver_starts(); ui_pair(op); CHECK(!nops && asked().what == DJI_ASK_PAIR);
        receiver_ends(); answers(1); rounds(4000); CHECK(nops == 1 && ops[0] == op);
        ui_pair(op + 1); CHECK(nops == 2);
    }
    begin(); receiver_starts(); ui_pair(1); ui_pair(2); CHECK(!nops && !asked().what);        /* left the page: neither */
    receiver_ends(); rounds(10000); CHECK(!nops);
    begin(); receiver_starts(); ui_pair(2); CHECK(nops == 1);                                   /* an end is never held */
}
static void a_new_choice_with_the_radio_free(void) {
    begin(); receiver_starts(); ui_press_tile(3); receiver_ends(); ui_press_tile(1);
    CHECK(question && !asked().what); question = 0; rounds(10000); CHECK(!question);
}
static void the_button_is_only_told(void) {
    begin(); receiver_starts(); CHECK(ui_button() == 0 && triggers == 1); rounds(250); CHECK(asked().what == DJI_ASK_BUTTON);
    receiver_ends(); answers(1); rounds(10000); CHECK(triggers == 1 && !asked().what);
}
static void a_shorter_list(void) {
    begin(); receiver_starts(); ui_press_tile(3); receiver_ends(); ui_shorter(); answers(1); rounds(4000); CHECK(!question && !asked().what);
}
static void held(int pair) { begin(); receiver_starts(); ui_key(13, 1); if (pair) ui_pair(1); else ui_press_tile(2); ui_key(13, 1); ui_key(13, 0); CHECK(asked().what); }
static void freed(void) { receiver_ends(); answers(1); }
static void nothing_came(void) { CHECK(!asked().what); rounds(10000); CHECK(!question && !nops); }
static void leaving_the_page_forgets_it(void) {
    for (int pair = 0; pair < 2; pair++) {
        held(pair); freed(); rounds(4000); CHECK(pair ? nops == 1 : question);                  /* the press itself, kept down and let go: no other one */
        held(pair); rounds(1000); CHECK(ui_key(27, 1) == 27); receiver_ends(); nothing_came();   /* Back while the receiver stops */
        held(pair); freed(); rounds(2000); ui_key(27, 1); nothing_came();                       /* Back while the radio settles */
        held(pair); freed(); rounds(2000); CHECK(ui_touch(0) == 77); CHECK(asked().what); ui_touch(1); nothing_came();
        for (int how = 0; how < 3; how++) { held(pair); freed(); rounds(1000); ui_closes(how); nothing_came(); }
        held(pair); freed(); rounds(1000); ui_closes(3); CHECK(asked().what); rounds(4000); CHECK(pair ? nops == 1 : question);     /* shown again */
    }
    CHECK(keys && touches && closed == 6);                                                      /* DJI's UI gets all of it */
    begin(); receiver_starts(); ui_press_tile(3); ui_key(27, 1); freed(); ui_press_tile(1); CHECK(question);        /* pressed again: at once */
}
static void down_and_held(int key) { begin(); receiver_starts(); ui_key(key, 1); ui_press_tile(2); CHECK(asked().what); }
static void which_button_is_down(void) {
    down_and_held(13); ui_key(27, 1); freed(); nothing_came(); ui_key(27, 0); ui_key(13, 0);              /* another one while the first is kept down */
    ui_key(5, 1); down_and_held(13); ui_key(5, 0); ui_key(13, 1); CHECK(asked().what);                   /* another one let go: the first is still down */
    ui_key(13, 0); ui_key(13, 1); freed(); nothing_came(); ui_key(13, 0);
    down_and_held(13); for (int i = 0; i < 12; i++) { rounds(250); ui_key(13, 1); } CHECK(asked().what); ui_key(13, 0);      /* kept down for 3 s */
    down_and_held(13); rounds(2000); ui_key(27, 1); freed(); nothing_came();                             /* the release never came */
    down_and_held(13); rounds(2000); ui_key(13, 1); freed(); nothing_came(); ui_key(13, 0);              /* nor here, and it is the same button */
}
static void djis_question_closing_is_not_the_menu(void) {
    begin(); ui_press_tile(2); receiver_starts(); ui_answer(1); ui_closes(0); CHECK(asked().what);
    freed(); rounds(4000); CHECK(question);
    begin(); ui_press_tile(2); receiver_starts(); ui_answer(1); rounds(250); ui_closes(0); freed(); question = 0; nothing_came();
}
static void another_receiver_forgets_it(void) {
    held(0); freed(); rounds(2000); receiver_starts(); rounds(250); CHECK(!asked().what); receiver_ends(); nothing_came();
}
static void between_two_batches(void) {
    held(0); freed(); posts = 0;
    for (int i = 0; i < 16; i++) ask_step(now += 250);
    CHECK(!question && posts == 1);                                                             /* not inside ask_step */
    ui_key(27, 1); signals(); CHECK(!question);                                                 /* left after it was posted */
    held(0); freed(); for (int i = 0; i < 16; i++) ask_step(now += 250);
    receiver_starts(); signals(); CHECK(!question); receiver_ends();
    held(0); freed(); queue_full = 1; rounds(4000); CHECK(!question); queue_full = 0; rounds(250); CHECK(question);
}
static void home_is_started(void) {
    begin(); receiver_starts(); ui_press_tile(1); CHECK(launches() == 1);
    const int fd = open(IN("run/home/lock"), O_RDWR | O_CREAT, 0644);
    CHECK(flock(fd, LOCK_EX | LOCK_NB) == 0);
    ui_press_tile(2); CHECK(launches() == 0);
    close(fd);
}

int main(int argc, char **argv) {
    static const char *const dirs[] = { "data", "data/analog", "run", "run/radio", "run/home", "run/menu", "run/fpvos" };
    const tg_host host = { .log = logs, .service_get = service };
    for (size_t i = 0; i < sizeof dirs / sizeof *dirs; i++) { char p[300]; snprintf(p, sizeof p, "%s/%s", argv[1], dirs[i]); mkdir(p, 0755); }
    put(RADIO_BOOT_ID, "boot-1\n");
    ask_init(&host);
    if (argc > 2) {                     /* a library without the pairing page: nothing waits */
        ui_reset(); receiver_starts(); ui_press_tile(2); CHECK(question && !asked().what);
    } else {
        free_radio_changes_nothing(); tile_waits_for_the_receiver(); homes_word_is_not_enough(); only_wanted_counts_too();
        the_current_aircraft_ends_the_receiver(); no_keeps_everything(); an_old_answer_does_not_count(); nobody_answers();
        started_while_djis_question_was_open(); pairing_waits(); a_new_choice_with_the_radio_free(); the_button_is_only_told();
        a_shorter_list(); leaving_the_page_forgets_it(); which_button_is_down(); djis_question_closing_is_not_the_menu(); another_receiver_forgets_it();
        between_two_batches(); home_is_started();
    }
    printf("ask%s: %d checks, %d failed\n", argc > 2 ? " (another version)" : "", all, bad);
    return bad != 0;
}
