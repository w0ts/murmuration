/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "seen.h"

#include <stdio.h>
#include <string.h>

seen_list seen_parse(const char *text, const char *boot) {
    seen_list l = { .src = -1 };
    char by[64], source[24], id[CRAFT_ID], end[12] = "";
    if (sscanf(text, "boot=%63s seq=%u source=%23s", by, &l.seq, source) != 3 || strcmp(by, boot)) return (seen_list){ .src = -1 };
    l.src = source_of(source);
    for (const char *p = text; *p; p += strcspn(p, "\n"), p += *p == '\n') {
        if (l.n < SEEN_MOST && sscanf(p, "seen id=%23s", id) == 1 && !strchr(id, '|')) memcpy(l.id[l.n++], id, sizeof id);
        else if (sscanf(p, "end=%11s", end) == 1) break;
    }
    l.whole = l.src >= 0 && (!strcmp(end, "ok") || !strcmp(end, "nothing"));
    return l;
}

int seen_has(const seen_list *l, const craft *c) {
    for (int i = 0; l->whole && c->id[0] && c->src == l->src && i < l->n; i++) if (!strcmp(l->id[i], c->id)) return 1;
    return 0;
}

fleet seen_bind(const fleet *f, const seen_list *l) {
    int only = -1, many = 0;
    if (!l->whole || l->n != 1 || l->src != SRC_FPVOS) return *f;
    for (int i = 0; i < f->n; i++) {
        if (f->c[i].src != l->src) continue;
        if (!strcmp(f->c[i].id, l->id[0])) return *f;
        only = i;
        many++;
    }
    return many == 1 ? seen_tie(f, only, l->id[0], 1) : *f;
}

static int may_be(const craft *c, const char *id) { return c->src == SRC_DJI && !c->id[0] && strcmp(c->not_id, id); }

int seen_who(const fleet *f, const seen_list *l, int now) {
    if (!l->whole || l->n != 1 || l->src != SRC_DJI) return -1;
    for (int i = 0; i < f->n; i++) if (f->c[i].src == SRC_DJI && !strcmp(f->c[i].id, l->id[0])) return -1;
    if (now >= 0 && now < f->n && may_be(&f->c[now], l->id[0])) return now;
    for (int i = 0; i < f->n; i++) if (may_be(&f->c[i], l->id[0])) return i;
    return -1;
}

fleet seen_tie(const fleet *f, int i, const char *id, int yes) {
    if (i < 0 || i >= f->n) return *f;
    craft c = f->c[i];
    snprintf(yes ? c.id : c.not_id, CRAFT_ID, "%s", id);
    return fleet_with(f, i, &c);
}

int seen_later(const craft *c, int64_t wall) { return c->later > wall && c->later - wall <= SEEN_LATER_S; }
