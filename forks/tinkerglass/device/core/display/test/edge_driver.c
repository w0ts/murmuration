/* Host driver for edge.h. Arguments: steps. Home lives and DJI's view has the focus at the start.
 *   +<ms>  time passes, a round each 20 ms     up down left right ok   a button: prints who got it: ask:<side>, dji or lost
 *   on0 on1 view0 view1 taken0 taken1 dialog0 dialog1 note  live0 live1 (Home counts) dead back (Home has gone, is there again)
 *   card (the panel comes) gone (its card goes) held0 held1 (a card is open, without a picture yet)
 *   raw:up  the reader's word was a round old: the worker gets the press all the same
 *   stuck:<ms>  the worker does nothing for so long
 *   ?  prints rest, asked, open or off    fits:<x>,<y>,<w>,<h>    theirs:<until>,<now> shows:<armed>,<drawn>,<answers>,<fits>
 * A wish or a panel that is taken back prints: back. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../edge.h"

static edge_state E;
static edge_sees S = { .on = 1, .view = 1 };
static long now = 100000;
static int live = 1, word;
static long said;

static void says(edge_does d) {
    static const char *const SIDE[] = { "none", "up", "down", "left", "right" };
    if (d == EDGE_ASK) printf("ask:%s ", SIDE[E.side]);
    if (d == EDGE_TAKE_BACK) printf("back ");
}

static void one_round(void) { says(edge_round(&E, &S, now)); word = edge_word(&E, &S, now); said = now; }

int main(int argc, char **argv) {
    static const char *const KEY[] = { "", "up", "down", "left", "right", "ok" }, *const PHASE[] = { "rest", "asked", "open", "off" };
    one_round();
    for (int i = 1; i < argc; i++) {
        const char *a = argv[i];
        int k = 1, x, y, w, h;
        word = edge_heard(word, said, now);
        while (k < 6 && strcmp(a, KEY[k])) k++;
        if (k < 6) {
            if (word & EDGE_CALM) { printf("lost "); continue; }
            if (k == 5) { printf("dji "); says(edge_other(&E, &S)); continue; }
            if (word & EDGE_DEAF) { printf("lost "); continue; }
            if (!(word & EDGE_OURS)) { printf("dji "); continue; }
            const edge_does d = edge_press(&E, (edge_side)k, &S, now);
            if (d == EDGE_NOTHING) printf("lost ");
            else says(d);
            word = edge_word(&E, &S, now);
        } else if (!strcmp(a, "raw:up")) { if (edge_press(&E, EDGE_UP, &S, now) == EDGE_ASK) says(EDGE_ASK); else printf("lost ");
        } else if (*a == '+') {
            for (long end = now + atol(a + 1); now < end;) { now += 20; if (!live && S.quiet_ms >= 0) S.quiet_ms += 20; one_round(); }
        } else if (!strncmp(a, "on", 2)) S.on = a[2] == '1';
        else if (!strncmp(a, "view", 4)) S.view = a[4] == '1';
        else if (!strncmp(a, "taken", 5)) S.taken = a[5] == '1';
        else if (!strncmp(a, "dialog", 6)) S.dialog = a[6] == '1';
        else if (!strncmp(a, "stuck:", 6)) now += atol(a + 6);
        else if (!strcmp(a, "note")) S.notes++;
        else if (!strncmp(a, "live", 4)) { live = a[4] == '1'; if (live) S.quiet_ms = 0; }
        else if (!strcmp(a, "dead")) S.quiet_ms = -1;
        else if (!strcmp(a, "back")) S.quiet_ms = 0;
        else if (!strcmp(a, "card")) { S.card = E.seq; S.held = 1; }
        else if (!strcmp(a, "gone")) S.card = 0, S.held = 0;
        else if (sscanf(a, "theirs:%d,%d", &x, &y) == 2) printf("%d ", edge_theirs(x, y));
        else if (!strncmp(a, "held", 4)) S.held = a[4] == '1';
        else if (!strcmp(a, "?")) printf("%s ", PHASE[E.phase]);
        else if (sscanf(a, "fits:%d,%d,%d,%d", &x, &y, &w, &h) == 4) printf("%d ", edge_fits(x, y, w, h));
        else if (sscanf(a, "shows:%d,%d,%d,%d", &x, &h, &y, &w) == 4) printf("%d ", edge_shows(&E, S.on, x, h, (uint32_t)y, w));
        else return 2;
    }
    putchar('\n');
    return 0;
}
