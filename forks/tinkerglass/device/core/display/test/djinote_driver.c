/* Host driver for djinote.c, linked with the stand-in UI. "pure": djinote.h alone, on a made-up clock. Commands on stdin:
 *   begin <0|1>            a file of the UI before (0: none; 1: the text in $WAS)
 *   s <ui> <motors> <radio|-> <ms>   the time goes on by ms, in steps of 250, the radio answers each 500 ("-": does not); prints linked armed lost known
 * "real" [library]: loads the library, then lines "<ui> <motors> <radio> <ms>" in real time; after each the file is printed on one line, "none" without it.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <dlfcn.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "../djinote.h"
#include "../djinote_in.h"
#include "tgc.h"

extern int fake_ui, fake_motors, fake_radio;
int _ZN11HdvtManager17modemRequestStateERh(void *self, uint8_t *state);

static void say(char level, const char *who, const char *fmt, ...) {
    va_list a;
    va_start(a, fmt);
    printf("%c %s ", level, who);
    vprintf(fmt, a);
    puts("");
    va_end(a);
}

static int pure(void) {
    char line[256], radio[8];
    int ui, motors, ms, had;
    int64_t now = 1000000;
    dn_radio r = { 0, 0 };
    dn_track t = dn_begin("");
    while (fgets(line, sizeof line, stdin)) {
        if (sscanf(line, "begin %d", &had) == 1) { t = dn_begin(had ? getenv("WAS") : ""); r = (dn_radio){ 0, 0 }; continue; }
        if (sscanf(line, "s %d %d %7s %d", &ui, &motors, radio, &ms) != 4) return 2;
        for (int at = 0; at < ms; at += 250) {
            now += 250;
            if (radio[0] != '-' && now % 500 == 0) r = dn_answer(r, atoi(radio), now);
            t = dn_step(t, ui, motors, dn_nobody(r, now), now);
        }
        printf("%d %d %d %d\n", t.linked, t.armed, t.lost, t.known);
    }
    return 0;
}

int main(int argc, char **argv) {
    static tg_host host = { .mod_id = "core.display", .log = say };
    char line[256], text[1024], p[TGC_PATH_MAX];
    int ms;
    if (argc > 1 && !strcmp(argv[1], "pure")) return pure();
    if (argc > 2 && !dlopen(argv[2], RTLD_NOW)) { puts(dlerror()); return 2; }
    djinote_init(&host);
    while (fgets(line, sizeof line, stdin)) {
        if (sscanf(line, "%d %d %d %d", &fake_ui, &fake_motors, &fake_radio, &ms) != 4) return 2;
        for (int at = 0; at < ms; at += 50, usleep(50000)) {
            uint8_t state = 99;
            if (at % 500 == 0) (void)_ZN11HdvtManager17modemRequestStateERh(NULL, &state);
            djinote_look();
            djinote_write();
        }
        if (tgc_read(tgc_join(p, sizeof p, TG_PATH_RUN, "radio/dji"), text, sizeof text) < 0) strcpy(text, "none");
        for (char *c = text; *c; c++) if (*c == '\n') *c = ' ';
        printf("%d|%s\n", (int)getpid(), text);
    }
    return 0;
}
