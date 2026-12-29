/* Host driver for atstart.h. Commands on stdin, this UI's pid is 42:
 *   session <line>        "whole tgd"
 *   dji <field>...        the file's lines, separated by spaces here; prints as_aircraft and as_heard
 *   run <step>...         <ms>:<whole>:<aircraft>:<taken>[:<sure>], one result each, up to the first final one
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include "../atstart.h"

static void run(char *steps) {
    static const char *const names[] = { "look", "open", "aircraft", "rescue", "taken", "no-session" };
    as_clock c = { -1, -1, -1 };
    char *save;
    for (char *t = strtok_r(steps, " \n", &save); t; t = strtok_r(NULL, " \n", &save)) {
        long now;
        int whole, aircraft, taken, sure = 0;
        if (sscanf(t, "%ld:%d:%d:%d:%d", &now, &whole, &aircraft, &taken, &sure) < 4) exit(2);
        const as_step_t s = as_step(&c, now, whole, aircraft, sure, taken);
        printf("%s\n", names[s]);
        if (s != AS_LOOK) return;
    }
}

int main(void) {
    char line[1024];
    while (fgets(line, sizeof line, stdin)) {
        long tgd;
        if (!strncmp(line, "session ", 8)) { const int w = as_whole(line + 8, 42, &tgd); printf("%d %ld\n", w, tgd); }
        else if (!strncmp(line, "dji ", 4)) {
            for (char *p = line + 4; *p; p++) if (*p == ' ') *p = '\n';
            printf("%d\n%d\n", as_aircraft(line + 4, 42), as_heard(line + 4, 42));
        } else if (!strncmp(line, "run ", 4)) run(line + 4);
        else return 2;
    }
    return 0;
}
