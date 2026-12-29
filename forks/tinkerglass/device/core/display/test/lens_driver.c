/* Host driver for lens.h. Groups are arrays, the last view on top. Commands on stdin:
 *   find <view> <skip> <view>...      numbers, skip 0: none; prints "at above skipped nearest"
 *   popup <popup> <lens> <view>...    as core.display for each frame: raise the popup if needed. A view from 90 on has
 *                                     a higher priority. Prints the order after three frames and how often it raised
 *   run <step>...                     the hidden GUI's states, one line each: "state redraw plane".
 *                                     u<hidden><card><pushed>: a round of the UI thread; w<alpha>: one of the worker
 *   early <first> <now>              lens_early
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include "../lens.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAX 32
typedef struct { int n; void *v[MAX]; } group;

static int count(void *g) { return ((group *)g)->n; }
static void *at(void *g, int i) { return ((group *)g)->v[i]; }
static const lens_views V = { count, at };
static int priority(void *v) { return (long)v >= 90; }

/* CoreGroup__RestackTop */
static void raise_view(group *g, void *v) {
    int i = 0;
    while (i < g->n && g->v[i] != v) i++;
    for (; i + 1 < g->n && priority(g->v[i + 1]) <= priority(v); i++) { g->v[i] = g->v[i + 1]; g->v[i + 1] = v; }
}

static group read_group(char **rest) {
    group g = { 0, { NULL } };
    for (char *t; g.n < MAX && (t = strtok_r(NULL, " \n", rest));) g.v[g.n++] = (void *)atol(t);
    return g;
}

static void popup(char **rest) {
    group g = read_group(rest);
    void *pop = g.v[0], *lens = g.v[1];
    int raised = 0;
    lens_memo memo = { NULL, NULL, 0 };
    g.n -= 2;
    memmove(g.v, g.v + 2, (size_t)g.n * sizeof g.v[0]);
    for (int frame = 0; frame < 3; frame++) {
        if (!lens_raise_popup(&memo, pop, lens_find(&V, &g, pop, lens))) continue;
        raise_view(&g, pop);
        raise_view(&g, lens);      /* the card shows: the worst case for moving every frame */
        raised++;
        lens_place p = lens_find(&V, &g, pop, lens);
        memo = (lens_memo){ pop, p.nearest, p.above };
    }
    for (int i = 0; i < g.n; i++) printf("%ld ", (long)g.v[i]);
    printf("raised %d\n", raised);
}

static void run(char **rest) {
    static const char *const names[] = { "off", "draw", "ready", "shown", "leave", "hidden" };
    int state = LENS_OFF, plane = -1;
    for (char *t; (t = strtok_r(NULL, " \n", rest));) {
        const int was = state;
        if (*t == 'u') state = lens_ui(state, t[1] == '1', t[2] == '1', t[3] == '1');
        else {
            const int alpha = atoi(t + 1);
            state = lens_plane(state, alpha);
            if (lens_alpha(state, alpha) != plane) plane = lens_alpha(state, alpha);
            else state = lens_plane_set(state, alpha);
        }
        printf("%s %d %d\n", names[state], lens_redraw(was, state), plane);
    }
}

int main(void) {
    char line[1024];
    while (fgets(line, sizeof line, stdin)) {
        char *rest = NULL, *cmd = strtok_r(line, " \n", &rest);
        if (!cmd) continue;
        if (!strcmp(cmd, "find")) {
            group g = read_group(&rest);
            void *view = g.v[0], *skip = g.v[1];
            g.n -= 2;
            memmove(g.v, g.v + 2, (size_t)g.n * sizeof g.v[0]);
            lens_place p = lens_find(&V, &g, view, skip);
            printf("%d %d %d %ld\n", p.at, p.above, p.skipped, (long)p.nearest);
        } else if (!strcmp(cmd, "popup")) popup(&rest);
        else if (!strcmp(cmd, "run")) run(&rest);
        else if (!strcmp(cmd, "early")) {
            const long first = atol(strtok_r(NULL, " \n", &rest)), now = atol(strtok_r(NULL, " \n", &rest));
            printf("%d\n", lens_early(first, now));
        }
        else return 2;
    }
    return 0;
}
