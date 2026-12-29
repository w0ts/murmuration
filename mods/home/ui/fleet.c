/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "fleet.h"

#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "radio_want.h"

enum { FILE_MOST = 4096 };
#define USED "used"             /* in the place of a name, in a receiver's line */

fleet fleet_empty(void) {
    fleet f = { .n = 0 };
    for (int i = 0; i < SRC_COUNT; i++) snprintf(f.receiver[i], sizeof f.receiver[i], "%s", SOURCES[i].usual);
    return f;
}

/* "<source>|<channel>|<name>" */
static int craft_parse(const char *s, craft *out) {
    char id[24];
    craft c = { 0 };
    const char *a = strchr(s, '|'), *b = a ? strchr(a + 1, '|') : NULL;
    if (!b || (size_t)(a - s) >= sizeof id || (size_t)(b - a - 1) >= sizeof c.channel || strlen(b + 1) >= sizeof c.name) return -1;
    snprintf(id, sizeof id, "%.*s", (int)(a - s), s);
    snprintf(c.channel, sizeof c.channel, "%.*s", (int)(b - a - 1), a + 1);
    snprintf(c.name, sizeof c.name, "%s", b + 1);
    c.src = source_of(id);
    if (c.src < 0 || (c.src != SRC_DJI && !channel_mhz(c.src, c.channel))) return -1;
    for (const char *p = c.name; *p; p++) if ((unsigned char)*p < 32) return -1;
    *out = c;
    return 0;
}

static void paired_parse(const char *s, craft *c) {
    char id[CRAFT_ID] = "";
    int self;
    long long later;
    if (sscanf(s, "%d|%lld|%23[^|\n]", &self, &later, id) < 2) return;
    c->self = self == 1;
    c->later = later;
    memcpy(c->id, id, sizeof c->id);
}

fleet fleet_parse(const char *text) {
    fleet f = fleet_empty();
    char line[128];
    for (const char *p = text; *p;) {
        const size_t n = strcspn(p, "\n");
        craft c;
        if (n < sizeof line) {
            memcpy(line, p, n);
            line[n] = 0;
            if (!strcmp(line, "resume=1")) f.resume = 1;
            else if (!strcmp(line, "analog=" ENGINE_RAVEN)) f.raven = 1;
            else if (!strncmp(line, "last=", 5) && !craft_parse(line + 5, &c)) { f.last = c; f.has_last = 1; }
            else if (!strncmp(line, "craft=", 6) && f.n < FLEET_MAX && !craft_parse(line + 6, &c) && c.name[0]) f.c[f.n++] = c;
            else if (!strncmp(line, "paired=", 7) && f.n) paired_parse(line + 7, &f.c[f.n - 1]);
            else if (!strncmp(line, "receiver=", 9) && !craft_parse(line + 9, &c)) {
                f.used[c.src] = !strcmp(c.name, USED) || strcmp(c.channel, SOURCES[c.src].usual) != 0;      /* from before this word: another than the usual one */
                memcpy(f.receiver[c.src], c.channel, sizeof c.channel);
            }
        }
        p += n + (p[n] == '\n');
    }
    return f;
}

fleet fleet_load(const char *path) {
    char text[FILE_MOST];
    return fleet_parse(radio_read(path, text, sizeof text) > 0 ? text : "");
}

static size_t put(char *out, size_t at, const char *key, const craft *c) {
    const int n = at < FILE_MOST ? snprintf(out + at, FILE_MOST - at, "%s=%s|%s|%s\n", key, SOURCES[c->src].id, c->channel, c->name) : 0;
    return at + (size_t)(n > 0 ? n : 0);
}

/* The file is safe, its new name is not yet: switched off within seconds, the goggles would have the file before it again */
static void name_safe(const char *path) {
    char dir[512];
    snprintf(dir, sizeof dir, "%s", path);
    char *end = strrchr(dir, '/');
    if (!end) return;
    *end = 0;
    const int fd = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (fd < 0) return;
    (void)fsync(fd);
    close(fd);
}

int fleet_store(const char *path, const fleet *f) {
    char text[FILE_MOST], tmp[512];
    size_t n = (size_t)snprintf(text, sizeof text, "resume=%d\n%s", f->resume, f->raven ? "analog=" ENGINE_RAVEN "\n" : "");
    if (f->has_last) n = put(text, n, "last", &f->last);
    for (int i = 1; i < SRC_COUNT; i++) {
        craft r = { .src = i };
        if (f->used[i]) snprintf(r.name, sizeof r.name, "%s", USED);
        memcpy(r.channel, f->receiver[i], sizeof r.channel);
        n = put(text, n, "receiver", &r);
    }
    for (int i = 0; i < f->n; i++) {
        const craft *c = &f->c[i];
        n = put(text, n, "craft", c);
        if ((c->id[0] || c->self || c->later) && n < sizeof text) n += (size_t)snprintf(text + n, sizeof text - n, "paired=%d|%lld|%s\n", c->self, (long long)c->later, c->id);
    }
    if (n >= sizeof text || snprintf(tmp, sizeof tmp, "%s.tmp", path) >= (int)sizeof tmp) return -1;
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    const int whole = write(fd, text, n) == (ssize_t)n && fsync(fd) == 0;
    if (close(fd) == 0 && whole && rename(tmp, path) == 0) { name_safe(path); return 0; }
    (void)unlink(tmp);
    return -1;
}

static int is_last(const fleet *f, int i) { return f->has_last && f->last.src == f->c[i].src && !strcmp(f->last.name, f->c[i].name); }

/* The last one is noted by its name. With two of that name nobody knows which of them it was: it stays as it is */
static int was_last(const fleet *f, int i) {
    int n = 0;
    for (int k = 0; k < f->n; k++) n += is_last(f, k);
    return i < f->n && n == 1 && is_last(f, i);
}

fleet fleet_with(const fleet *f, int i, const craft *c) {
    fleet out = *f;
    if (i < 0 || i > f->n || i >= FLEET_MAX) return out;
    out.c[i] = *c;
    if (was_last(f, i)) {                   /* it is started after power-on as it is called now, on the channel it has now */
        out.last = *c;
        if (c->src == f->last.src && !strcmp(c->channel, f->c[i].channel)) memcpy(out.last.channel, f->last.channel, sizeof out.last.channel);     /* it may have been changed in flight */
    }
    if (i == f->n) out.n++;
    return out;
}

fleet fleet_without(const fleet *f, int i) {
    fleet out = *f;
    if (i < 0 || i >= f->n) return out;
    if (was_last(f, i)) out.last.name[0] = 0;
    memmove(&out.c[i], &out.c[i + 1], (size_t)(f->n - i - 1) * sizeof out.c[0]);
    out.n--;
    return out;
}

fleet fleet_first(const fleet *f, int i) {
    fleet out = *f;
    if (i <= 0 || i >= f->n) return out;
    memmove(&out.c[1], &out.c[0], (size_t)i * sizeof out.c[0]);
    out.c[0] = f->c[i];
    return out;
}

const char *fleet_engine(const fleet *f, int src) { return src == SRC_ANALOG && f->raven ? ENGINE_RAVEN : SOURCES[src].id; }

int craft_same(const craft *a, const craft *b) {
    return a->src == b->src && !strcmp(a->channel, b->channel) && !strcmp(a->name, b->name);
}
