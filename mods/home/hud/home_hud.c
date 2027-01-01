/* home_hud: the look of fpvOS's HUD over a receiver's picture, for every receiver.
 *
 * Home knows what is to be said and tells it here, a few lines at a time; this program only draws. The drawing is the authors' own code,
 * taken whole (authors/, with one small hook: authors/hook.patch). It lies on core.display's overlay card (tg_popup.h), so it goes away
 * under the panels and DJI's menus and takes no key. The card is ours while we hold its lock, as with Home's strip.
 *
 *   home_hud <folder of the fonts> <folder run> [file for the times]
 *
 * From Home, on stdin, one key each line, "end" makes it one message. What is not in a message is not shown. Tabs between the parts:
 *   style=arena|canopy   theme=0..4   rec=<s>
 *   bar=<pixels>                             the black bar at each side of the picture: ARENA stays in it when it has room there
 *   a<side><row>=<lead>\t<text>              ARENA: a line, the lead in red;     g<side>=<0..100>\t<0|1|2>   its bar, 1 amber, 2 red
 *   f<side><place>=<value>\t<unit>           CANOPY: a figure;                   b<side><place>=<name>\t<0..100>\t<0|1|2>   a bar
 *   r<side><row>=<text>                      CANOPY: a row
 *   w=<red|amber>\t<text>                    a warning, in the middle, 3 at most. With any style, and there is nothing to switch it off
 * To Home, on stdout, for each message: up=1 while our card is there, else up=0.
 *
 * It ends when Home does (stdin; and by the kernel, should it hang then), and when Home says nothing for SILENT_MS: then the receiver
 * shows its own signs again, and may have its own card there before: an animation leaves that alone. However it
 * ends, the kernel takes the lock back, and with it the card goes.
 *
 * Memory: one buffer for the whole band, panels and warnings; the flat panel goes back to the kernel as soon as both are there.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only
 */
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

/* The authors' margins are for a HUD that moves with the aircraft. And only the rows that panels of size 0.7 reach */
#include "fpvos_layers.h"
#undef FPVOS_PAN_MX
#undef FPVOS_PAN_MB
#define FPVOS_PAN_MX 0
#define FPVOS_PAN_MB 0
#define MAP_Y0 840
#define HUD_PANEL_DONE(h, right) panel_done(h, right)
struct fpvos_ui_hud;
static void panel_done(struct fpvos_ui_hud *h, int right);
#include "fpvos_ui_hud.c"

#include "tg_contract.h"
#include "tg_popup.h"
#include "tg_theme.h"

enum { SIZE = 7, GAP_MS = 250, FRAME_MS = 100, LOCK_MS = 100, SILENT_MS = 2500, TIMES_MS = 5000, WARNINGS = 3, WARN_TALL = 54, WARN_GAP = 5, PAD = 16 };
enum { BAND = MAP_H, MESSAGE = 2048 };
/* Where the warnings are: 0 at the bottom, between the corners; 1 at the top. The card is one rectangle, and one from the top to the
 * corners would cost some 11 MB more: so at the top they have a small card, and the corners are away as long as there is a warning */
#ifndef HUD_WARN_TOP
#define HUD_WARN_TOP 0
#endif
enum { WARN_TOP_Y = 106, WARN_X = 410, WARN_W = MAP_W - 2 * WARN_X, WARN_H = WARNINGS * (WARN_TALL + WARN_GAP) };
/* ARENA: its lines and the full bar end before this; the full bar's length without a black bar, and what is left free of one, both ends together */
enum { ARENA_ROOM = 232, ARENA_BAR = 306, ARENA_EDGE = 26 };

typedef struct { int x, y, w, h; } place;

typedef struct {
    int style, theme, rec, bar;
    fpvos_ui_hud_spots spots;
    fpvos_arena_panel panel[2];
    struct { int red; char text[48]; } warn[WARNINGS];
    int warnings;
} said;

typedef struct {
    char file[256], tmp[256], lock_file[256];
    int lock;
    place at;
    tg_popup_hdr *map;
    size_t len;
    dev_t dev;
    ino_t ino;
} card;

static int give_ground; /* 2 MB less and a slower drawing: only to measure it against the other way */

static int64_t now_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_BOOTTIME, &t);
    return (int64_t)t.tv_sec * 1000000 + t.tv_nsec / 1000;
}

/* The whole pages of it, back to the kernel. They are zeros when they are touched again */
static void release(void *from, size_t size) {
    const uintptr_t page = (uintptr_t)sysconf(_SC_PAGESIZE), a = ((uintptr_t)from + page - 1) & ~(page - 1), b = ((uintptr_t)from + size) & ~(page - 1);
    if (b > a) (void)madvise((void *)a, b - a, MADV_DONTNEED);
}

static void panel_done(struct fpvos_ui_hud *h, int right) {
    h->have[right] = 0; /* Home says only what is new: nothing is kept to compare with (drawn[] is never touched) */
    if (give_ground) release(h->ground[right], sizeof h->ground[right]), h->ground_made[right] = 0;
    if (right) release(h->wing, sizeof h->wing);
}

/* ---- the card ---- */

static int card_is_there(const card *c) {
    struct stat st;
    return c->map && lstat(c->file, &st) == 0 && st.st_dev == c->dev && st.st_ino == c->ino;
}

static void card_unmap(card *c) {
    if (c->map) munmap(c->map, c->len);
    c->map = NULL;
}

static void card_give(card *c) {
    if (card_is_there(c)) unlink(c->file);
    card_unmap(c);
    if (c->lock >= 0) close(c->lock);
    c->lock = -1;
}

static int card_take(card *c) {
    if (c->lock >= 0) return 1;
    const int fd = open(c->lock_file, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return 0;
    if (flock(fd, LOCK_EX | LOCK_NB) < 0) { close(fd); return 0; }
    c->lock = fd;
    unlink(c->file); /* what somebody before us left would be shown until our first frame */
    return 1;
}

/* A new file, written whole before it is mapped: a hole on a full storage would end us at the first touch */
static int card_make(card *c, place at) {
    static const uint8_t none[65536];
    const tg_popup_hdr head = { .magic = TG_POPUP_MAGIC, .x = at.x, .y = at.y, .w = at.w, .h = at.h };
    card_unmap(c);
    c->at = at, c->len = sizeof head + (size_t)at.w * (size_t)at.h * 4;
    unlink(c->tmp);
    const int fd = open(c->tmp, O_RDWR | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    int bad = 0;
    for (size_t at = 0; at < c->len && !bad;) {
        const ssize_t n = write(fd, none, c->len - at < sizeof none ? c->len - at : sizeof none);
        if (n <= 0) bad = 1;
        else at += (size_t)n;
    }
    struct stat st;
    void *p = bad || pwrite(fd, &head, sizeof head, 0) != (ssize_t)sizeof head || fstat(fd, &st) < 0 ? MAP_FAILED : mmap(NULL, c->len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (p == MAP_FAILED) { unlink(c->tmp); return -1; }
    c->map = p, c->dev = st.st_dev, c->ino = st.st_ino;
    return 0;
}

static int in_bars(const said *s) { return s->style && s->bar >= ARENA_ROOM; }

/* Nothing of ARENA in the picture: its ground has a wide soft edge */
static void only_in_bars(fpvos_ui_hud *h, const said *s) {
    if (!in_bars(s)) return;
    for (int r = 0; r < BAND; r++) memset(h->shown + r * MAP_W + s->bar, 0, (size_t)(MAP_W - 2 * s->bar) * 4);
}

/* ---- the warnings, between the panels ---- */

static void warnings(fpvos_ui_hud *h, const said *s) {
    int left = WARN_X, right = WARN_X + WARN_W;
    for (int r = 0; r < BAND; r++) {
        if (h->span[0][r].to > left) left = h->span[0][r].to;
        if (h->span[1][r].to > h->span[1][r].from && h->span[1][r].from < right) right = h->span[1][r].from;
    }
    const surf_t band = { .px = h->shown, .w = MAP_W, .h = BAND };
    for (int r = 0; r < WARN_H && r < BAND; r++) memset(h->shown + r * MAP_W + left, 0, (size_t)(right - left) * 4);
    for (int i = 0; i < s->warnings; i++) {
        const font_t *f = &h->font[F_STATE];
        const theme_t *t = &THEMES[s->theme];
        char text_[sizeof s->warn[i].text];
        snprintf(text_, sizeof text_, "%s", s->warn[i].text);
        int w = text_width(f, text_);
        for (size_t n = strlen(text_); n && w > right - left - 2 * PAD - 4; w = text_width(f, text_)) text_[--n] = 0;
        const int x = (left + right - w) / 2, y = i * (WARN_TALL + WARN_GAP);
        for (int r = y; r < y + WARN_TALL; r++)
            for (int q = x - PAD; q < x + w + PAD; q++) h->shown[r * MAP_W + q] = THEME_OVER(0xd0, THEME_NIGHT);
        (void)text(band, f, x, y + (WARN_TALL + f->ascent * 7 / 10) / 2, text_, s->warn[i].red ? t->crit : t->warn);
    }
}

/* ---- what Home says ---- */

static int number(const char *s, int from, int to) {
    const long n = strtol(s, NULL, 10);
    return n < from ? from : n > to ? to : (int)n;
}

/* the part after the next tab; an empty one when there is none */
static char *cut(char *s) {
    char *t = strchr(s, '\t');
    if (!t) return s + strlen(s);
    *t = 0;
    return t + 1;
}

static uint32_t level_rgb(int warn, uint32_t normal) { return warn == 2 ? FPVOS_ARENA_RED : warn == 1 ? FPVOS_ARENA_AMBER : normal; }

static void line(said *s, char *l) {
    char *v = strchr(l, '=');
    if (!v) return;
    *v++ = 0;
    const int side = l[0] && l[1] == '1', at = l[0] && l[1] && l[2] >= '0' && l[2] <= '9' ? l[2] - '0' : 0;
    if (!strcmp(l, "style")) s->style = !strcmp(v, "arena");
    else if (!strcmp(l, "theme")) s->theme = number(v, 0, FPVOS_UI_HUD_THEMES - 1);
    else if (!strcmp(l, "rec")) s->rec = number(v, 0, 359999);
    else if (!strcmp(l, "bar")) s->bar = number(v, 0, MAP_W / 2);
    else if (!strcmp(l, "w")) {
        if (s->warnings == WARNINGS) return;
        char *what = cut(v);
        s->warn[s->warnings].red = !strcmp(v, "red");
        snprintf(s->warn[s->warnings++].text, sizeof s->warn[0].text, "%s", what);
    } else if (l[0] == 'a' && at < 3) {
        static const float first[2] = { 0.07f, 0.075f };
        char *what = cut(v);
        fpvos_arena_panel *p = &s->panel[side];
        if (p->rows >= 3) return;
        fpvos_arena_row *r = fpvos_arena_add(p, first[side] + 0.085f * (float)p->rows, 0.07f, 0xffffff);
        snprintf(r->text, sizeof r->text, "%s", what);
        if (v[0]) snprintf(r->lead, sizeof r->lead, "%s ", v), r->lead_rgb = FPVOS_ARENA_RED;
    } else if (l[0] == 'g') {
        const int warn = number(cut(v), 0, 2);
        const fpvos_arena_part bar = { side ? 0.018f : 0.0f, side ? 0.027f : 0.04f, (float)number(v, 0, 100) / 100.0f, level_rgb(warn, THEMES[s->theme].data) };
        s->panel[side].part[0] = bar, s->panel[side].parts = 1;
    } else if (l[0] == 'f' && at < 3) {
        char *unit = cut(v);
        snprintf(s->spots.figure[side][at].value, sizeof s->spots.figure[0][0].value, "%s", v);
        snprintf(s->spots.figure[side][at].unit, sizeof s->spots.figure[0][0].unit, "%s", unit);
    } else if (l[0] == 'b' && at < 2) {
        char *level = cut(v), *warn = cut(level);
        snprintf(s->spots.bar[side][at].label, sizeof s->spots.bar[0][0].label, "%s", v);
        s->spots.bar[side][at].level = (float)number(level, 0, 100) / 100.0f, s->spots.bar[side][at].warn = number(warn, 0, 2), s->spots.bar[side][at].thin = at;
    } else if (l[0] == 'r' && at < 2) snprintf(s->spots.row[side][at], sizeof s->spots.row[0][0], "%s", v);
}

static const said nothing = { .rec = -1 };

/* What has come. 1: a whole message is in `out`; 0: not yet; -1: Home has ended */
static int hear(said *out) {
    static char in[MESSAGE];
    static size_t have;
    static said next = { .rec = -1 };
    static int skip; /* a line that is longer than any of ours */
    int whole = 0;
    const ssize_t n = read(STDIN_FILENO, in + have, sizeof in - 1 - have);
    if (n == 0) return -1;
    if (n < 0) return errno == EINTR || errno == EAGAIN ? 0 : -1;
    have += (size_t)n, in[have] = 0;
    char *from = in;
    for (char *e; (e = strchr(from, '\n')) != NULL; from = e + 1) {
        *e = 0;
        if (skip) skip = 0;
        else if (!strcmp(from, "end")) *out = next, next = nothing, whole = 1;
        else line(&next, from);
    }
    have -= (size_t)(from - in);
    memmove(in, from, have + 1);
    if (have == sizeof in - 1) have = 0, skip = 1;
    return whole;
}

/* ---- */

typedef struct { int drawings; int64_t last, most, sum, begun; } times;

static void tell_times(const char *file, const times *t, int up) {
    struct rusage u;
    char tmp[300], text_[256];
    if (!file || getrusage(RUSAGE_SELF, &u) < 0) return;
    const int64_t cpu = ((int64_t)u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1000 + (u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 1000;
    const int n = snprintf(text_, sizeof text_, "pid=%d\nup=%d\nseconds=%lld\ndrawings=%d\nlast_us=%lld\nmean_us=%lld\nmost_us=%lld\ncpu_ms=%lld\npeak_kb=%ld\n", (int)getpid(), up,
                           (long long)((now_us() - t->begun) / 1000000), t->drawings, (long long)t->last, (long long)(t->drawings ? t->sum / t->drawings : 0), (long long)t->most, (long long)cpu, u.ru_maxrss);
    snprintf(tmp, sizeof tmp, "%s.tmp", file);
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC | O_NOFOLLOW, 0644);
    if (fd < 0) return;
    const int ok = write(fd, text_, (size_t)n) == n;
    if (close(fd) || !ok || rename(tmp, file)) unlink(tmp);
}

/* One drawing, onto the card. How many us until the next one that only an animation needs, 0: none; -1: the card cannot be made */
static int draw(fpvos_ui_hud *h, card *c, const said *s, int64_t now) {
    static fpvos_ui_hud_spots spots;
    const int top = HUD_WARN_TOP && s->warnings;
    const place at = top ? (place){ WARN_X, WARN_TOP_Y, WARN_W, WARN_H } : (place){ 0, MAP_Y0, MAP_W, BAND };
    const int fresh = !card_is_there(c) || memcmp(&at, &c->at, sizeof at) != 0;
    if (fresh && card_make(c, at) < 0) return -1;
    fpvos_ui_hud_data d = fpvos_ui_hud_none();
    d.link_pct = 100, d.quiet_edge = 1, d.style = (uint8_t)s->style, d.rec_s = s->rec, d.spots = &spots;
    spots = s->spots;
    fpvos_arena_panel panel[2] = { s->panel[0], s->panel[1] };
    for (int i = 0; i < 2; i++) {
        if (in_bars(s) && s->bar < ARENA_BAR + ARENA_EDGE) panel[i].part[0].value *= (float)(s->bar - ARENA_EDGE) / ARENA_BAR; /* 100 % ends where the picture begins */
        spots.arena[i] = &panel[i];
    }
    static int opened;
    /* CANOPY unfolds over 0.4 s, its letters out of black: made for 60 drawings a second, and here there are few. So it has done that before */
    if (!opened) opened = 1, (void)fpvos_ui_hud_draw(h, h->shown, &d, s->theme, (uint64_t)now - 5000000u);
    const int next = fpvos_ui_hud_draw(h, h->shown, &d, s->theme, (uint64_t)now);
    only_in_bars(h, s);
    warnings(h, s);
    (void)tg_popup_write_card(c->map, h->shown + at.x, MAP_W, 0);
    if (fresh && rename(c->tmp, c->file) < 0) { unlink(c->tmp); card_unmap(c); return -1; }
    return next;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    card c = { .lock = -1 };
    snprintf(c.file, sizeof c.file, "%s/" TG_FILE_OVERLAY, argv[2]);
    snprintf(c.lock_file, sizeof c.lock_file, "%s/" TG_FILE_OVERLAY_LOCK, argv[2]);
    snprintf(c.tmp, sizeof c.tmp, "%s/" TG_FILE_OVERLAY ".hud", argv[2]);
    const char *file = argc > 3 ? argv[3] : NULL;
    give_ground = getenv("HUD_GIVE_GROUND") != NULL;
    signal(SIGPIPE, SIG_IGN);
    (void)prctl(PR_SET_PDEATHSIG, SIGKILL);
    (void)setpriority(PRIO_PROCESS, 0, 10); /* after the video */
    fpvos_ui_hud *h = fpvos_ui_hud_open(argv[1]);
    if (!h) { fprintf(stderr, "home_hud: no fonts in %s, or no memory\n", argv[1]); return 1; }
    fpvos_ui_hud_place(h, 0, 0, SIZE);
    fpvos_ui_hud_layered(h, 1);
    static said want, shown; /* compared as bytes: all of them begin as zeros */
    want.rec = shown.rec = -1;
    times t = { .begun = now_us() };
    int64_t heard = t.begun, drawn = 0, told = t.begun, due = 0;
    int asked = 0, up = 0, code = 0;
    for (;;) {
        int64_t now = now_us();
        const int changed = asked && (!up || memcmp(&want, &shown, sizeof want) != 0);
        int64_t wait = heard + SILENT_MS * 1000 - now;
        if (changed && drawn + GAP_MS * 1000 - now < wait) wait = drawn + GAP_MS * 1000 - now;
        if (changed && c.lock < 0 && wait < LOCK_MS * 1000) wait = LOCK_MS * 1000;
        if (due && due - now < wait) wait = due - now;
        struct pollfd in = { .fd = STDIN_FILENO, .events = POLLIN };
        const int n = poll(&in, 1, wait > 0 ? (int)(wait / 1000 + 1) : 0);
        if (n < 0 && errno != EINTR) { code = 1; break; }
        now = now_us();
        if (n > 0) {
            const int got = hear(&want);
            if (got < 0) break;
            if (got) {
                heard = now, asked = 1;
                if (!card_is_there(&c)) up = 0; /* somebody took it away while we stood still */
                if (write(STDOUT_FILENO, up ? "up=1\n" : "up=0\n", 5) < 0 && errno != EAGAIN) break;
            }
        }
        if (now - heard >= SILENT_MS * 1000) break;
        if (due && now >= due && !card_is_there(&c)) due = 0;
        const int differs = asked && (!up || memcmp(&want, &shown, sizeof want) != 0);
        const int news = want.warnings != shown.warnings || memcmp(want.warn, shown.warn, sizeof want.warn) != 0;
        if ((differs && (news || now - drawn >= GAP_MS * 1000)) || (due && now >= due && up)) {
            if (!card_take(&c)) { up = 0; continue; }
            shown = want;
            const int next = draw(h, &c, &want, now);
            const int64_t end = now_us();
            if (next < 0) { fprintf(stderr, "home_hud: no card: %s\n", strerror(errno)); code = 1; break; }
            up = 1, drawn = now, due = next ? now + (next < FRAME_MS * 1000 ? FRAME_MS * 1000 : next) : 0;
            t.last = end - now, t.sum += t.last, t.drawings++;
            if (t.last > t.most) t.most = t.last;
        }
        if (now - told >= TIMES_MS * 1000) told = now, tell_times(file, &t, up);
    }
    card_give(&c);
    tell_times(file, &t, 0);
    fpvos_ui_hud_close(h);
    return code;
}
