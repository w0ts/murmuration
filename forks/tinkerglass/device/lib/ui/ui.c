/*
 * tg_ui platform part: the screen (NV12 frames on the video plane through
 * DJI's display HAL, the same path the PC Display bridge uses for decoded
 * video), the GUI-hide lease, the buttons, and screenshots. In popup mode the
 * frames go to core.display instead (a shared file the UI itself shows). Host builds
 * (-DTG_HOST) write frames to files and read keys from $TG_UI_KEYS.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#ifndef TG_HOST
#include <sys/inotify.h>
#endif
#include <sys/stat.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/un.h>
#ifdef __linux__
#include <sys/syscall.h>
#endif
#include <time.h>
#include <unistd.h>
#ifndef TG_HOST
#include <linux/input.h>
#endif

#include "tgc.h"
#include "ui_internal.h"
#include "tg_popvideo.h"

static volatile sig_atomic_t g_stop;
static void on_stop(int sig) { (void)sig; g_stop = 1; }

void ui_log(tg_ui *ui, char level, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    tgc_vlog(level, ui ? ui->app : "ui", fmt, ap);
    va_end(ap);
}

uint32_t *tg_ui_pixels(tg_ui *ui) { ui->direct = 1; return ui->px; }
int tg_ui_present_lines(tg_ui *ui, const uint64_t lines[TG_UI_LINES]) {
    enum { ACROSS = TG_UI_W / 16, ALL = ACROSS * TG_UI_H };
    const tg_popup_hdr *h = ui->popup_map;
    /* only then a line of the canvas is one of the card */
    const int exact = ui->popup && h && h->w == TG_UI_W && h->h == TG_UI_H;
    uint64_t all[TG_UI_LINES];
    if (exact && ui->ndamage) {          /* what else was drawn on is told in the same way */
        memcpy(all, lines, sizeof all);
        for (int i = 0; i < ui->ndamage; i++) {
            const ui_box b = ui->damage[i];
            for (int y = b.y0; y < b.y1; y++)
                for (int at = y * ACROSS + b.x0 / 16; at <= y * ACROSS + (b.x1 - 1) / 16; at++) all[at / 64] |= 1ull << (at % 64);
        }
        lines = all;
    }
    int first = ALL, last = -1;
    for (int i = 0; i < TG_UI_LINES; i++) {
        if (!lines[i]) continue;
        if (first == ALL) first = i * 64 + __builtin_ctzll(lines[i]);
        last = i * 64 + 63 - __builtin_clzll(lines[i]);
    }
    if (last >= ALL) last = ALL - 1;
    if (last >= first) ui_damage(ui, (ui_box){ 0, first / ACROSS, TG_UI_W, last / ACROSS + 1 });
    ui->lines = exact ? lines : NULL;
    const int r = tg_ui_present(ui);
    ui->lines = NULL;
    return r;
}
uint32_t *tg_ui_pixels_in(tg_ui *ui, int x, int y, int w, int h) {
    ui->pane_ok = 0;
    ui_damage(ui, (ui_box){ x, y, x + w, y + h });
    return ui->px;
}

int tg_ui_load_palette(tg_ui *ui) {
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_UI_PALETTE);
    struct stat st;
    if (stat(p, &st) < 0) {
        ui->pal_warned = 0;
        if (!ui->pal_loaded && !ui->style_loaded) return 0;
        if (ui->pal_loaded) ui->palette = NULL;
        if (ui->style_loaded) ui->style = NULL;
        ui->pal_loaded = ui->style_loaded = 0;
        ui->pal_stamp = 0;
        return 1;
    }
    if (!S_ISREG(st.st_mode)) {
        if (!ui->pal_warned) {
            ui_log(ui, 'E', "palette path %s is not a regular file", p);
            ui->pal_warned = 1;
        }
        return 0;
    }
    long long stamp = (long long)st.st_ino * 1000003LL + (long long)st.st_size * 7919LL +
                      (long long)st.st_mtim.tv_sec * 1000000000LL + st.st_mtim.tv_nsec;
    if (!stamp) stamp = 1;
    if (stamp == ui->pal_stamp) return 0;
    tg_style_file f = { .style = { 0 } };
    int fd = open(p, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) return 0;
    struct stat fst;
    if (fstat(fd, &fst) < 0 || !S_ISREG(fst.st_mode)) {
        close(fd);
        if (!ui->pal_warned) {
            ui_log(ui, 'E', "palette path %s is not a regular file", p);
            ui->pal_warned = 1;
        }
        return 0;
    }
    ssize_t n = read(fd, &f, sizeof f);
    char extra;
    ssize_t more_r = n == (ssize_t)sizeof f ? read(fd, &extra, 1) : 0;
    close(fd);
    if (n < 0 || more_r < 0) return 0;
    ui->pal_stamp = stamp;
    int plain = n == (ssize_t)sizeof f.head && f.head.version == TG_PALETTE_VERSION;
    int styled = n == (ssize_t)sizeof f && f.head.version == TG_PALETTE_VERSION_STYLED;
    if (!(plain || styled) || more_r > 0 || f.head.magic != TG_PALETTE_MAGIC) {
        if (!ui->pal_warned) {
            ui_log(ui, 'E', "invalid palette file %s", p);
            ui->pal_warned = 1;
        }
        return 0;
    }
    ui->pal_warned = 0;
    /* A file without a style takes back only a style that came from a file: one that the
     * program set stays. */
    int same_style = styled ? ui->style_loaded && memcmp(&ui->style_buf, &f.style, sizeof f.style) == 0
                            : !ui->style_loaded;
    if (ui->pal_loaded && memcmp(&ui->pal_buf, &f.head.palette, sizeof f.head.palette) == 0 && same_style)
        return 0;
    ui->pal_buf = f.head.palette;
    ui->pal_loaded = 1;
    ui->palette = &ui->pal_buf;
    if (styled) {
        ui->style_buf = f.style;
        ui->style = &ui->style_buf;
    } else if (ui->style_loaded) ui->style = NULL;
    ui->style_loaded = styled;
    return 1;
}

/* ---- NV12 (BT.709, limited range), 2048-byte stride ---------------------- */

#define STRIDE 2048                     /* the video plane wants 256-aligned NV12 strides */
#define LUMA (STRIDE * TG_UI_H)
#define FRAME_BYTES (LUMA + LUMA / 2)

__attribute__((unused)) static void to_nv12(const uint32_t *px, uint8_t *out) {
    uint8_t *uv = out + LUMA;
    for (int y = 0; y < TG_UI_H; y += 2) {
        const uint32_t *r0 = px + (size_t)y * TG_UI_W, *r1 = r0 + TG_UI_W;
        uint8_t *y0 = out + (size_t)y * STRIDE, *y1 = y0 + STRIDE, *c = uv + (size_t)(y / 2) * STRIDE;
        for (int x = 0; x < TG_UI_W; x += 2) {
            int rs = 0, gs = 0, bs = 0;
            const uint32_t q[4] = { r0[x], r0[x + 1], r1[x], r1[x + 1] };
            uint8_t *dst[4] = { &y0[x], &y0[x + 1], &y1[x], &y1[x + 1] };
            for (int k = 0; k < 4; k++) {
                int r = (q[k] >> 16) & 255, g = (q[k] >> 8) & 255, b = q[k] & 255;
                *dst[k] = (uint8_t)(16 + ((47 * r + 157 * g + 16 * b + 128) >> 8));
                rs += r; gs += g; bs += b;
            }
            rs >>= 2; gs >>= 2; bs >>= 2;
            c[x] = (uint8_t)(128 + ((-26 * rs - 87 * gs + 112 * bs + 128) >> 8));
            c[x + 1] = (uint8_t)(128 + ((112 * rs - 102 * gs - 10 * bs + 128) >> 8));
        }
    }
}

/* ---- screenshots (tg dev snap) while the app is in front --------------------- */

static void answer_screencap(tg_ui *ui) {
    if (ui->popup) return;        /* the UI is in front and core.display answers */
    char req[TGC_PATH_MAX], out[TGC_PATH_MAX], buf[16] = "";
    tgc_join(req, sizeof req, TG_PATH_RUN, TG_FILE_SCREENCAP_REQ);
    if (access(req, F_OK) != 0) return;
    long n = tgc_read(req, buf, sizeof buf);
    unlink(req);
    int s = n > 0 ? atoi(buf) : 1;
    if (s != 2 && s != 4) s = 1;
    int w = TG_UI_W / s, h = TG_UI_H / s;
    uint32_t *o = malloc((size_t)w * h * 4);
    if (!o) return;
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            unsigned sum[4] = { 0, 0, 0, 0 };
            for (int dy = 0; dy < s; dy++)
                for (int dx = 0; dx < s; dx++) {
                    uint32_t p = ui->px[(size_t)(y * s + dy) * TG_UI_W + x * s + dx];
                    for (int c = 0; c < 4; c++) sum[c] += (p >> (8 * c)) & 255;
                }
            uint32_t v = 0;
            for (int c = 0; c < 4; c++) v |= (sum[c] / (unsigned)(s * s)) << (8 * c);
            o[(size_t)y * w + x] = v;
        }
    tgc_join(out, sizeof out, TG_PATH_RUN, TG_FILE_SCREENCAP);
    tgc_write_atomic(out, o, (size_t)w * h * 4, 0644);
    free(o);
}

/* ---- UI state for host tools (tg ui): line-based, rewritten only when it changes ---- */

#define ST_CAP 65536
#define ST_OUT_CAP (2 * ST_CAP + 512)     /* header (token, app, numbers) + view + modal */
#define ST_FIELD 240

/* whole records only: one that does not fit is dropped, never cut (the host parses lines) */
static void st_add(char *buf, size_t *n, size_t cap, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static void st_add(char *buf, size_t *n, size_t cap, const char *fmt, ...) {
    if (!buf || *n >= cap - 1) return;
    va_list ap;
    va_start(ap, fmt);
    int k = vsnprintf(buf + *n, cap - *n, fmt, ap);
    va_end(ap);
    if (k < 0 || *n + (size_t)k >= cap) buf[*n] = 0;
    else *n += (size_t)k;
}

/* one field: tabs and line breaks become spaces, cut on a character boundary */
static const char *st_field(char out[ST_FIELD + 1], const char *s) {
    size_t i = 0;
    for (; s && s[i] && i < ST_FIELD; i++) out[i] = s[i] == '\t' || s[i] == '\n' || s[i] == '\r' ? ' ' : s[i];
    if (s && s[i]) while (i && ((unsigned char)s[i] & 0xc0) == 0x80) i--;
    out[i] = 0;
    return out;
}

static int st_ready(tg_ui *ui) {
    if (ui->st_out) return 1;
    ui->st_view = malloc(ST_CAP);
    ui->st_modal = malloc(ST_CAP);
    ui->st_last = malloc(ST_OUT_CAP);
    ui->st_out = malloc(ST_OUT_CAP);
    if (!ui->st_view || !ui->st_modal || !ui->st_last || !ui->st_out) {
        free(ui->st_view); free(ui->st_modal); free(ui->st_last); free(ui->st_out);
        ui->st_view = ui->st_modal = ui->st_last = ui->st_out = NULL;
        return 0;
    }
    ui->st_view_n = ui->st_modal_n = ui->st_last_n = 0;
    return 1;
}

static const char *const ITEM_KIND[] = { "submenu", "toggle", "choice", "slider", "action", "header", "picker",
                                         "hero", "live", "row", "alert", "note", "filter", "bar", "log", "meter", "tile" };

void ui_state_pane(tg_ui *ui, const tg_ui_screen *s) {
    if (!st_ready(ui)) return;
    char a[ST_FIELD + 1], b[ST_FIELD + 1], c[ST_FIELD + 1], d[ST_FIELD + 1];
    char *o = ui->st_view;
    size_t *n = &ui->st_view_n;
    *n = 0;
    ui->st_modal_n = 0;
    st_add(o, n, ST_CAP, "view\tpane\nfocus\t%s\npage\t%d\ntab\t%d\n", s->focus ? "content" : "rail", s->dim_rail ? 1 : 0, s->tab);
    for (int i = 0; i < s->ntabs; i++)
        st_add(o, n, ST_CAP, "rail\t%d\t%s\t%s\n", i, st_field(a, s->tabs[i].label), st_field(b, s->tabs[i].value));
    st_add(o, n, ST_CAP, "title\t%s\nnote\t%s\t%d\nstatus\t%s\nhint\t%s\nsel\t%d\n", st_field(a, s->head.title),
           st_field(b, s->head.note), s->head.note_failed, st_field(c, s->head.status), st_field(d, s->hint),
           s->scroll ? -1 : s->sel);   /* a scrolling pane's sel counts the rows above, no selection */
    for (int i = 0; i < s->n; i++) {
        const tg_ui_item *it = &s->items[i];
        int k = it->kind >= 0 && it->kind < (int)(sizeof ITEM_KIND / sizeof ITEM_KIND[0]) ? it->kind : 0;
        char flags[4] = "", *f = flags;
        if (tg_ui_move(it, 1, 0, 0) == 0) *f++ = 's';
        if (it->danger) *f++ = 'd';
        *f = 0;
        st_add(o, n, ST_CAP, "item\t%d\t%s\t%s\t%s\t%s\t%s\t%s\n", i, ITEM_KIND[k], flags, st_field(a, it->label),
               st_field(b, it->value), st_field(c, it->detail), st_field(d, it->tag));
    }
}

void ui_state_message(tg_ui *ui, const char *title, const char *text) {
    if (!st_ready(ui)) return;
    char a[ST_FIELD + 1], b[ST_FIELD + 1];
    ui->st_view_n = ui->st_modal_n = 0;
    st_add(ui->st_view, &ui->st_view_n, ST_CAP, "view\tmessage\ntitle\t%s\ntext\t%s\n", st_field(a, title), st_field(b, text));
}

void ui_state_dropdown(tg_ui *ui, const char *title, const char *const *options, int n, int current, int sel) {
    if (!st_ready(ui)) return;
    char a[ST_FIELD + 1];
    ui->st_modal_n = 0;
    st_add(ui->st_modal, &ui->st_modal_n, ST_CAP, "modal\tdropdown\nmtitle\t%s\nmsel\t%d\nmcurrent\t%d\n", st_field(a, title), sel, current);
    for (int i = 0; i < n; i++) st_add(ui->st_modal, &ui->st_modal_n, ST_CAP, "option\t%d\t%s\n", i, st_field(a, options[i]));
}

void ui_state_dialog(tg_ui *ui, const char *title, const char *text, const char *ok, const char *alt, int danger, int focus) {
    if (!st_ready(ui)) return;
    char a[ST_FIELD + 1], b[ST_FIELD + 1];
    ui->st_modal_n = 0;
    st_add(ui->st_modal, &ui->st_modal_n, ST_CAP, "modal\tdialog\nmtitle\t%s\nmtext\t%s\nmsel\t%d\nmdanger\t%d\n",
           st_field(a, title), st_field(b, text), focus, danger);
    st_add(ui->st_modal, &ui->st_modal_n, ST_CAP, "option\t0\t%s\noption\t1\t%s\n", st_field(a, ok), st_field(b, alt ? alt : "Cancel"));
}

void ui_state_detail(tg_ui *ui, const char *title, const char *text, int first, int lines) {
    if (!st_ready(ui)) return;
    char a[ST_FIELD + 1], b[ST_FIELD + 1];
    ui->st_modal_n = 0;
    st_add(ui->st_modal, &ui->st_modal_n, ST_CAP, "modal\tdetail\nmtitle\t%s\nmtext\t%s\nmsel\t%d\nmlines\t%d\n",
           st_field(a, title), st_field(b, text), first, lines);
}

void ui_state_modal_end(tg_ui *ui) { ui->st_modal_n = 0; }

/* The host's token while its request is fresh, else "": without a host nothing is written. */
static const char *st_request(tg_ui *ui) {
    char p[TGC_PATH_MAX];
    struct stat st;
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_UI_STATE_REQ);
    if (stat(p, &st) != 0 || labs((long)(time(NULL) - st.st_mtime)) > TG_LIMIT_UI_STATE_REQ_S) {
        ui->st_token[0] = ui->st_written[0] = 0;
        ui->st_last_n = 0;                       /* the next request gets the state even if nothing changed */
        memset(&ui->st_req, 0, sizeof ui->st_req);
        return ui->st_token;
    }
    if (st.st_ino != ui->st_req.st_ino || st.st_size != ui->st_req.st_size ||
        st.st_mtim.tv_sec != ui->st_req.st_mtim.tv_sec || st.st_mtim.tv_nsec != ui->st_req.st_mtim.tv_nsec) {
        char b[sizeof ui->st_token];
        if (tgc_read(p, b, sizeof b) < 0) b[0] = 0;
        size_t k = strcspn(b, "\t\r\n");
        b[k] = 0;
        memcpy(ui->st_token, b, k + 1);
        ui->st_req = st;
    }
    return ui->st_token;
}

static void st_write(tg_ui *ui, int shown) {
    if (!ui->st_live) return;
    const char *token = st_request(ui);
    if (!*token || !st_ready(ui)) return;
    size_t n = 0;
    st_add(ui->st_out, &n, ST_OUT_CAP, "req\t%s\npid\t%d\napp\t%s\nopen\t%d\nkeys\t%u\ndropped\t%u\n", token, (int)getpid(), ui->app,
           shown, ui->st_keys, ui->st_dropped);
    if (shown) {
        memcpy(ui->st_out + n, ui->st_view, ui->st_view_n);
        n += ui->st_view_n;
        memcpy(ui->st_out + n, ui->st_modal, ui->st_modal_n);
        n += ui->st_modal_n;
    }
    if (n == ui->st_last_n && !memcmp(ui->st_out, ui->st_last, n)) return;
    char head[64], p[TGC_PATH_MAX], tmp[TGC_PATH_MAX + 16];
    int hn = snprintf(head, sizeof head, "tgui\t1\nseq\t%u\n", ++ui->st_seq);
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_UI_STATE);
    snprintf(tmp, sizeof tmp, "%s.%d", p, (int)getpid());
    /* no fsync: what is on screen now, worthless after a power cut */
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return;
    int ok = write(fd, head, (size_t)hn) == hn && write(fd, ui->st_out, n) == (ssize_t)n;
    fchmod(fd, 0644);
    close(fd);
    if (!ok || rename(tmp, p) < 0) {             /* retried at the next call, the key wait's polls included */
        unlink(tmp);
        ui->st_written[0] = 0;
        return;
    }
    memcpy(ui->st_last, ui->st_out, n);
    ui->st_last_n = n;
    snprintf(ui->st_written, sizeof ui->st_written, "%s", token);
}

void ui_state_flush(tg_ui *ui) { st_write(ui, 1); }

/* while waiting for a key: a new request gets the state at once, not at the next key */
void ui_state_poll(tg_ui *ui) {
    if (!ui->st_live) return;
    const char *token = st_request(ui);
    if (*token && strcmp(token, ui->st_written)) st_write(ui, 1);
}

/* An app's lock file, which core.display checks every round and removes when nobody holds it. That
 * can fall between our open and our lock: the lock counts only while the path still names the locked
 * file. Its check also takes the lock for a moment, so one refusal does not mean another app. */
static int lock_file(const char *path) {
    for (int tries = 0; tries < 20; tries++) {
        if (tries) usleep(2000);
        int fd = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
        if (fd < 0) return -1;
        struct stat locked, named;
        if (flock(fd, LOCK_EX | LOCK_NB) == 0 && fstat(fd, &locked) == 0 && stat(path, &named) == 0 &&
            locked.st_dev == named.st_dev && locked.st_ino == named.st_ino) return fd;
        close(fd);
    }
    errno = EWOULDBLOCK;
    return -1;
}

/* ---- core.display's socket ------------------------------------------------ */

/* ui->sound_fd, and where to send to. -1: errno */
static int display_socket(tg_ui *ui, struct sockaddr_un *a) {
    char path[TGC_PATH_MAX];
    *a = (struct sockaddr_un){ .sun_family = AF_UNIX };
    tgc_join(path, sizeof path, TG_PATH_RUN, TG_FILE_UI_SOUND_SOCKET);
    if (strlen(path) >= sizeof a->sun_path) { errno = ENAMETOOLONG; return -1; }
    strcpy(a->sun_path, path);
    if (ui->sound_fd < 0) {
        ui->sound_fd = socket(AF_UNIX, SOCK_DGRAM, 0);
        if (ui->sound_fd >= 0 &&
            (fcntl(ui->sound_fd, F_SETFD, FD_CLOEXEC) < 0 ||
#ifdef TG_HOST   /* scripted keys come faster than the reader empties the queue (10 on Linux) */
             setsockopt(ui->sound_fd, SOL_SOCKET, SO_SNDTIMEO, &(struct timeval){ .tv_sec = 1 }, sizeof(struct timeval)) < 0)) {
#else
             fcntl(ui->sound_fd, F_SETFL, O_NONBLOCK) < 0)) {
#endif
            int e = errno;
            close(ui->sound_fd);
            ui->sound_fd = -1;
            errno = e;
        }
    }
    return ui->sound_fd < 0 ? -1 : 0;
}

/* One datagram to core.display's worker: a button sound, or 'f' (popup frame). 1 sent, else 0 with errno. */
static int display_send(tg_ui *ui, unsigned char what) {
    struct sockaddr_un a;
    if (display_socket(ui, &a) < 0) return 0;
    return sendto(ui->sound_fd, &what, 1, 0, (struct sockaddr *)&a, sizeof a) == 1;
}

/* ---- popup mode: frames for core.display ---------------------------------- */

/* video memory for `size` bytes that others can be given, zeroed, and its descriptor. mem NULL: none, or it is switched off */
static ui_canvas video_take(tg_ui *ui, size_t size, int *fd);
static int video_give(ui_canvas *mem);

static int g_popup_video = -1;
int tg_ui_popup_video(void) { return g_popup_video; }

/* core.display's answer: it showed the first frame */
static int popup_shown(void) {
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_POPUP ".shown");
    return access(p, F_OK) == 0;
}

#ifndef __linux__   /* the mods' host tests on macOS */
#define fallocate(fd, mode, off, len) ftruncate(fd, (off) + (len))
#endif

/* The frame file: in RAM behind a link at the path core.display reads, since on /data a write can
 * wait for the flash (330 ms seen). Room is reserved, as a full tmpfs is a SIGBUS at the first write
 * otherwise; without room it is on /data. The lock tells core.display that the file is in use: it
 * empties the one a crashed app left. -1: neither. `life`, for frames in video memory: only the first page and those from there on
 * get room, the pixels' place stays empty. */
static int popup_room(int fd, off_t len, off_t life) {
    const off_t page = sysconf(_SC_PAGESIZE), from = life / page * page;
    if (!life) return fallocate(fd, 0, 0, len);
    return ftruncate(fd, len) || fallocate(fd, 0, 0, page) || fallocate(fd, 0, from, len - from) ? -1 : 0;
}

static int popup_file(const char *p, off_t len, off_t life) {
    char ram[TGC_PATH_MAX];
    tgc_join(ram, sizeof ram, TG_PATH_RAM_TMP, TG_FILE_POPUP_FRAME);
    unlink(p);
    unlink(ram);
    int fd = open(ram, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
    if (fd >= 0) {
        if (flock(fd, LOCK_SH) == 0 && popup_room(fd, len, life) == 0 && symlink(ram, p) == 0) return fd;
        close(fd);
        unlink(ram);
    }
    fd = open(p, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
    if (fd >= 0 && popup_room(fd, len, life) == 0) return fd;
    ui_log(NULL, 'W', "popup: no room for its picture: %s", strerror(errno));
    if (fd >= 0) { close(fd); unlink(p); }
    return -1;
}

/* It reads /proc and counts, and touches neither the card nor the network nor a lock: only a halted program, or one without any turn,
 * keeps it from that */
static void *aside_run(void *arg) {
    tg_ui *ui = arg;
    char path[64];
    snprintf(path, sizeof path, "/proc/self/task/%ld/stat", ui->first_tid);
    life_first f = { .at = tgc_mono_ms() };
    struct pollfd end = { ui->aside_fd[0], POLLIN, 0 };
    for (;;) {
        const int r = poll(&end, 1, LIFE_ASIDE_MS);
        if (r > 0 || (r < 0 && errno != EINTR)) return NULL;
        life_proc p;
        const int known = life_stat_read(path, &p) == 0;
        life_aside(ui->life, &f, known ? &p : NULL, tgc_mono_ms());
    }
}

/* Without it the drawing thread's own count is all there is, as before */
static void aside_begin(tg_ui *ui) {
#ifdef __linux__
    ui->first_tid = syscall(SYS_gettid);
#endif
    ui->aside_fd[0] = ui->aside_fd[1] = -1;
    int why = pipe(ui->aside_fd) < 0 ? errno : 0;
    if (!why) {
        for (int i = 0; i < 2; i++) (void)fcntl(ui->aside_fd[i], F_SETFD, FD_CLOEXEC);
        sigset_t all, was;                      /* a signal is for the thread that waits for the buttons */
        sigfillset(&all);
        pthread_sigmask(SIG_SETMASK, &all, &was);
        why = pthread_create(&ui->aside, NULL, aside_run, ui);
        pthread_sigmask(SIG_SETMASK, &was, NULL);
        if (!why) return;
        close(ui->aside_fd[0]);
        close(ui->aside_fd[1]);
    }
    ui->aside_fd[0] = ui->aside_fd[1] = -1;
    ui_log(ui, 'W', "popup: no second sign of life: %s", strerror(why));
}

/* Before the record is unmapped */
static void aside_end(tg_ui *ui) {
    if (!ui->life || ui->aside_fd[1] < 0) return;
    (void)!write(ui->aside_fd[1], "", 1);       /* a child may still have the pipe: closing it alone would not be seen */
    pthread_join(ui->aside, NULL);
    close(ui->aside_fd[0]);
    close(ui->aside_fd[1]);
    ui->aside_fd[0] = ui->aside_fd[1] = -1;
}

#define UI_DRAWS_MS 5000             /* so long drawing alone counts as a sign of life (tg_life.h) */

#ifndef TG_HOST
static int keys_not_ours(tg_ui *ui);
#endif

/* The drawing thread's sign of life. After a silence first the buttons: with the count core.display puts the popup back, and then
 * nobody can tell any more what was pressed for DJI's menu */
static void first_counts(tg_ui *ui) {
    const int64_t now = tgc_mono_ms();
#ifndef TG_HOST
    if (now - ui->counted_ms >= LIFE_QUIET_MS / 2) (void)keys_not_ours(ui);
#endif
    ui->counted_ms = now;
    life_beat(ui->life);
}

/* The file, mapped, or NULL */
static void *popup_file_map(tg_ui *ui, off_t life) {
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_POPUP);
    ui->popup_fd = popup_file(p, (off_t)ui->popup_len, life);
    if (ui->popup_fd < 0) return NULL;
    void *m = mmap(NULL, ui->popup_len, PROT_READ | PROT_WRITE, MAP_SHARED, ui->popup_fd, 0);
    return m == MAP_FAILED ? NULL : m;
}

/* What belongs to the frames and to the sign of life, whichever memory they lie in. The memory of one that is still shown is
 * core.display's until it has unmapped it */
static void popup_unmap(tg_ui *ui) {
    void *file = ui->popup_file ? ui->popup_file : ui->popup_map;
    if (file) munmap(file, ui->popup_len);
    if (ui->popup_mem.mem && video_give(&ui->popup_mem) < 0) ui_log(ui, 'E', "popup: its video memory could not be given back: it is ours until the end");
    ui->popup_map = NULL;
    ui->popup_file = NULL;
    ui->popup_mem_fd = g_popup_video = -1;
    if (ui->popup_fd < 0) return;
    char p[TGC_PATH_MAX];
    unlink(tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_POPUP));
    unlink(tgc_join(p, sizeof p, TG_PATH_RAM_TMP, TG_FILE_POPUP_FRAME));
    close(ui->popup_fd);
    ui->popup_fd = -1;
}

static tg_popup_hdr popup_head(const tg_ui *ui, uint32_t magic) {
    return (tg_popup_hdr){ .magic = magic, .x = ui->pop_x, .y = ui->pop_y, .w = ui->pop_w, .h = ui->pop_h };
}

static int popup_in_file(tg_ui *ui) {
    ui->popup_map = popup_file_map(ui, 0);
    if (!ui->popup_map) return -1;
    *ui->popup_map = popup_head(ui, TG_POPUP_MAGIC);
    return 0;
}

static int popup_hand_over(tg_ui *ui) {
    struct sockaddr_un a;
    struct stat st;
    return fstat(ui->popup_fd, &st) == 0 && display_socket(ui, &a) == 0 && tg_popvideo_send(ui->sound_fd, &a, ui->popup_mem_fd, &st) ? 0 : -1;
}

static int g_popup_no_video;        /* it was tried in vain: not again in this program, each try holds a page up */

/* A whole page only: a small card costs little. -1: as if nobody had tried, and it is to be a file */
static int popup_in_video(tg_ui *ui) {
    if (g_popup_no_video || ui->pop_w != TG_UI_W || ui->pop_h != TG_UI_H) return -1;
    const size_t life = tg_popup_life_at(ui->pop_w, ui->pop_h);
    ui->popup_mem = video_take(ui, life, &ui->popup_mem_fd);
    if (!ui->popup_mem.mem) return -1;
    ui->popup_file = popup_file_map(ui, (off_t)life);
    if (ui->popup_file) {
        ui->popup_map = (tg_popup_hdr *)(void *)ui->popup_mem.px;
        *ui->popup_map = popup_head(ui, TG_POPUP_MAGIC);
        *(tg_popup_hdr *)ui->popup_file = popup_head(ui, TG_POPUP_MAGIC_VIDEO);
        ui->looked_ms = tgc_mono_ms();
        ui->unseen_ms = 0;
        ui->was_seen = 0;
        g_popup_video = ui->popup_mem_fd;
        if (popup_hand_over(ui) == 0) { ui_log(ui, 'I', "popup: its picture is in video memory"); return 0; }
    }
    ui_log(ui, 'W', "popup: its picture cannot be handed over: %s", strerror(errno));
    g_popup_no_video = 1;
    popup_unmap(ui);
    return -1;
}

/* The sign of life is in the file in both cases */
static void popup_live(tg_ui *ui, uint32_t how) {
    void *file = ui->popup_file ? ui->popup_file : ui->popup_map;
    ui->life = (tg_life *)(void *)((char *)file + tg_popup_life_at(ui->pop_w, ui->pop_h));
    life_begin(ui->life);
    ui->life->how = how;
    ui->life->spare = ui->wish;      /* before the first picture: core.display goes by it */
    aside_begin(ui);
}

/* Nobody shows what is in the video memory: into a file, as ever. Without room for one there is no popup any more, and the app hears
 * that it is to end */
static void popup_to_file(tg_ui *ui) {
    const uint32_t how = ui->life->how;
    ui_log(ui, 'W', "popup: core.display does not show it from video memory: a file from now on");
    if (!ui->was_seen) g_popup_no_video = 1;
    aside_end(ui);
    ui->life = NULL;
    __atomic_store_n(&ui->popup_map->magic, 0, __ATOMIC_RELEASE);       /* for a program that has it from us */
    popup_unmap(ui);
    if (popup_in_file(ui) < 0) { popup_unmap(ui); return; }
    popup_live(ui, how);
}

/* Frames in video memory: whether core.display shows them, from the first one on. After a restart of the UI it needs them again, and
 * it takes a popup off by itself, too: one that was seen has more time. 1: they are in a file now, and there is no frame in it yet */
static int popup_look(tg_ui *ui) {
    const int64_t now = tgc_mono_ms();
    if (!ui->popup_mem.mem || !ui->popup_map->seq || now - ui->looked_ms < TG_POPVIDEO_LOOK_MS) return 0;
    ui->looked_ms = now;
    if (popup_shown()) { ui->unseen_ms = 0; ui->was_seen = 1; return 0; }
    if (!ui->unseen_ms) ui->unseen_ms = now;
    if (now - ui->unseen_ms < (ui->was_seen ? TG_POPVIDEO_AGAIN_MS : TG_POPVIDEO_ANSWER_MS)) { (void)popup_hand_over(ui); return 0; }
    popup_to_file(ui);
    return ui->popup_map != NULL;
}

static int popup_open(tg_ui *ui) {
    char l[TGC_PATH_MAX];
    tgc_join(l, sizeof l, TG_PATH_RUN, TG_FILE_POPUP_LOCK);
    ui->popup_lock = lock_file(l);
    if (ui->popup_lock < 0) {
        if (errno != EWOULDBLOCK) {
            ui_log(ui, 'W', "popup: %s: %s", l, strerror(errno));
            return -1;
        }
        ui_log(ui, 'W', "popup: another app has one open");
        return -2;
    }
    ui->popup_len = tg_popup_life_at(ui->pop_w, ui->pop_h) + sizeof(tg_life);
    /* A crashed holder can leave both its mapping and its acknowledgement behind. */
    char ack[TGC_PATH_MAX];
    tgc_join(ack, sizeof ack, TG_PATH_RUN, TG_FILE_POPUP ".shown");
    unlink(ack);
    if (popup_in_video(ui) < 0 && popup_in_file(ui) < 0) return -1;
    ui->waited_ms = ui->counted_ms = tgc_mono_ms();
    ui->popup = 1;
    popup_live(ui, 0);
    (void)display_send(ui, 'f');   /* core.display prepares the slide while the app draws */
    return 0;
}

static void popup_close(tg_ui *ui) {
    aside_end(ui);
    ui->life = NULL;
    popup_unmap(ui);
    if (ui->popup_lock >= 0) {
        close(ui->popup_lock);
        (void)display_send(ui, 'f');   /* the card goes now */
    }
    ui->popup_lock = -1;
    ui->popup = 0;
}

/* the card's changed pixels, premultiplied (the UI's bitmaps are), published with the changed
 * area so core.display copies and redraws only that (tg_popup.h) */
static int popup_present(tg_ui *ui) {
    if (tgc_mono_ms() - ui->waited_ms < UI_DRAWS_MS) first_counts(ui);   /* one that only draws takes no button */
    (void)popup_look(ui);
    tg_popup_hdr *h = ui->popup_map;
    if (!h) return -1;               /* popup_to_file found no room */
    tg_popup_rect a[UI_DAMAGE] = { { 0, 0, h->w, h->h } };
    int n = 1;
    if (h->seq && !ui->direct)
        for (n = 0; n < ui->ndamage; n++)
            a[n] = (tg_popup_rect){ ui->damage[n].x0 - h->x, ui->damage[n].y0 - h->y, ui->damage[n].x1 - h->x, ui->damage[n].y1 - h->y };
    ui->ndamage = 0;
    /* a frame that was drawn whole is compared whole */
    if (!tg_popup_write_lines(h, ui->px + (size_t)h->y * TG_UI_W + h->x, TG_UI_W, 0, a, n, h->seq && !ui->direct ? ui->lines : NULL)) return 0;
    if (ui->popup_file) __atomic_store_n(&((tg_popup_hdr *)ui->popup_file)->seq, h->seq, __ATOMIC_RELEASE);   /* there is a picture */
    tg_popup_wake(ui->popup_file ? ui->popup_file : h);
    (void)display_send(ui, 'f');   /* not taken: core.display looks every 20 ms anyway */
    if (!ui->pushed++) ui_log(ui, 'I', "first popup frame");
    return 0;
}


/* While it waits for a button. 1: there is no popup any more, see popup_to_file */
static int popup_gone(tg_ui *ui) {
    if (popup_look(ui)) (void)popup_present(ui);
    return ui->popup && !ui->popup_map;
}

enum { UI_KEY_BACK_HELD = TG_UI_CLICK + 1 };

/* ---- the pointer ---------------------------------------------------------- */

/* the screen's targets changed under the pointer: resting, it chooses nothing, and whatever it
 * reaches next counts as new */
void ui_pointer_anchor(tg_ui *ui) {
    ui->anchored = 1;
    ui->anchor_x = ui->ptr_x;
    ui->anchor_y = ui->ptr_y;
    ui->hover = (tg_ui_target){ 0 };
}

/* x, y: where the pointer is, or for a click where the trigger was pressed */
static int pointer_event(tg_ui *ui, int x, int y, int click) {
    ui->ptr_x = x;
    ui->ptr_y = y;
    if (!ui->pointer) return click ? TG_UI_OK : TG_UI_NONE;
    /* aimed off the screen: not a click on what is behind the card */
    if (click && (x < 0 || y < 0 || x >= TG_UI_W || y >= TG_UI_H)) return TG_UI_NONE;
    if (!click && ui->anchored &&
        llabs((long long)x - ui->anchor_x) < UI_HOVER_SLACK && llabs((long long)y - ui->anchor_y) < UI_HOVER_SLACK)
        return TG_UI_NONE;
    ui->anchored = 0;
    tg_ui_target t = ui_hit_at(ui, x, y);
    int same = t.zone == ui->hover.zone && t.index == ui->hover.index;
    int left_tab = ui->hover.zone == TG_UI_TAB;      /* its highlight goes */
    /* a click may open another screen: its target at the same zone and index is a new one */
    ui->hover = click ? (tg_ui_target){ 0 } : t;
    int target = t.zone == TG_UI_TAB || t.zone == TG_UI_ITEM || t.zone == TG_UI_CUSTOM;
    if (!click && (same || (!target && !left_tab))) return TG_UI_NONE;
    ui->hit = t;
    ui->pointing = 1;
    /* a list the click opens goes under the clicked row, which may not be the drawn selection */
    if (click && t.zone == TG_UI_ITEM) ui_row_box(ui, t.index);
    return click ? TG_UI_CLICK : TG_UI_POINT;
}

/* a button moved the selection: the resting hand must not take it back */
static void pointer_rest(tg_ui *ui) {
    ui->pointing = 0;
    ui_pointer_anchor(ui);
    ui_touch_cancel(ui);
}

void tg_ui_pointer(tg_ui *ui, int on) { ui->pointer = on; }
tg_ui_target tg_ui_hit(const tg_ui *ui) { return ui->hit; }
void tg_ui_target_add(tg_ui *ui, int x, int y, int w, int h, int id) { ui_hit_add(ui, x, y, w, h, TG_UI_CUSTOM, id); }
void tg_ui_targets_clear(tg_ui *ui) { ui->nhits = 0; }

#ifndef TG_HOST
/* ---- device: DJI display HAL ------------------------------------------- */

typedef struct { const char *name; void *attach, *detach, *rsv; } hal_dev_t;
typedef int (*pop_cb_t)(void *inst, int8_t plane, void *fb, void *user);

static struct {
    int (*initialize)(hal_dev_t *tbl);
    int (*device_open)(const char *name, void *cfg, void **h);
    int (*device_start)(void *h, void *cfg);
    int (*mem_alloc)(void *ion, void **mem, uint32_t size, uint32_t align, uint32_t a5, uint32_t a6);
    int (*mem_map)(void *mem, void **va);
    int (*mem_sync)(void *mem, uint32_t to_device);     /* these two only for a canvas in video memory: NULL when there are none */
    int (*mem_free)(void *mem);
    int (*mem_get_fd)(void *mem, int *fd);              /* only for a popup in video memory */
    int (*display_open)(void *dev, void **disp, uint8_t vop);
    int (*aquire_plane)(void *disp, uint8_t mode, int8_t *plane);
    int (*release_plane)(void *disp, int8_t plane);
    int (*register_frame_cycle_callback)(void *disp, int8_t plane, pop_cb_t cb, void *user);
    int (*push_frame)(void *disp, int8_t plane, void *fb);
    int (*blending_set)(void *disp, int8_t plane, void *cfg);
} H;
static hal_dev_t g_devs[3];

/* frame descriptor (duss_frame_buffer) fields, as the decoder fills them */
#define FRM_DESC_SZ 0x330
#define FRM_MEM 0x20
#define U32(p, o) (*(uint32_t *)((uint8_t *)(p) + (o)))
#define PTR(p, o) (*(void **)((uint8_t *)(p) + (o)))

typedef struct __attribute__((packed)) {
    uint8_t enable, glb_alpha_en, pre_blend, _pad0;
    uint32_t glb_alpha_val;
    uint8_t alg, order, _pad1[2];
    uint32_t pos;
    int32_t hoffset, voffset;
} disp_blend_t;

static int hal_load(void) {
    static int done;
    if (done) return done > 0 ? 0 : -1;
    done = -1;
    void *h = dlopen("libduml_hal.so", RTLD_NOW | RTLD_GLOBAL);
    if (!h) return -1;
#define L(f, n) do { *(void **)&H.f = dlsym(h, n); if (!H.f) return -1; } while (0)
    L(initialize, "duss_hal_initialize");
    L(device_open, "duss_hal_device_open");
    L(device_start, "duss_hal_device_start");
    L(mem_alloc, "duss_hal_mem_alloc");
    L(mem_map, "duss_hal_mem_map");
    *(void **)&H.mem_sync = dlsym(h, "duss_hal_mem_sync");
    *(void **)&H.mem_free = dlsym(h, "duss_hal_mem_free");
    *(void **)&H.mem_get_fd = dlsym(h, "duss_hal_mem_get_fd");
    L(display_open, "duss_hal_display_open");
    L(aquire_plane, "duss_hal_display_aquire_plane");
    L(release_plane, "duss_hal_display_release_plane");
    L(register_frame_cycle_callback, "duss_hal_display_register_frame_cycle_callback");
    L(push_frame, "duss_hal_display_push_frame");
    L(blending_set, "duss_hal_display_plane_blending_set");
#undef L
    void *ai = dlsym(h, "duss_hal_attach_ion_mem"), *di = dlsym(h, "duss_hal_detach_ion_mem");
    void *ad = dlsym(h, "duss_hal_attach_disp"), *dd = dlsym(h, "duss_hal_detach_disp");
    if (!ai || !di || !ad || !dd) return -1;
    g_devs[0] = (hal_dev_t){ "/dev/ion0", ai, di, NULL };
    g_devs[1] = (hal_dev_t){ "/dev/dji_display", ad, dd, NULL };
    g_devs[2] = (hal_dev_t){ NULL, NULL, NULL, NULL };
    if (H.initialize(g_devs) != 0) return -1;
    done = 1;
    return 0;
}

static void *g_ion;             /* one for the whole program */

static void *ion_open(void) {
    uint32_t zero = 0;
    void *ion = NULL;
    if (!g_ion && H.device_open("/dev/ion0", &zero, &ion) == 0 && H.device_start(ion, &zero) == 0) g_ion = ion;
    return g_ion;
}

/* A program that is started from here would keep the video memory of a canvas that was given back long ago */
static void ion_fds_private(void) {
    DIR *d = opendir("/proc/self/fd");
    if (!d) return;
    for (struct dirent *e; (e = readdir(d));) {
        char to[64];
        const ssize_t n = readlinkat(dirfd(d), e->d_name, to, sizeof to - 1);
        if (n <= 0) continue;
        to[n] = 0;
        if (strstr(to, "/ion") || strstr(to, "dmabuf") || strstr(to, "/dji_display")) (void)fcntl(atoi(e->d_name), F_SETFD, FD_CLOEXEC);
    }
    closedir(d);
}

static int on_pop(void *inst, int8_t plane, void *fb, void *user) {
    (void)inst; (void)plane;
    tg_ui *ui = user;
    pthread_mutex_lock(&ui->mu);
    for (int i = 0; i < UI_FRAMES; i++) if (ui->desc[i] == fb) ui->busy[i] = 0;
    pthread_mutex_unlock(&ui->mu);
    return 0;
}

static int screen_open(tg_ui *ui) {
    if (hal_load() < 0) { ui_log(ui, 'E', "display HAL not available"); return -1; }
    uint32_t zero = 0;
    if (!(ui->ion = ion_open())) {
        ui_log(ui, 'E', "ion0 unavailable");
        return -1;
    }
    for (int i = 0; i < UI_FRAMES; i++) {
        void *d = calloc(1, FRM_DESC_SZ);
        if (!d || H.mem_alloc(ui->ion, (void **)((uint8_t *)d + FRM_MEM), FRAME_BYTES, 0x80, 0, 0) != 0) {
            ui_log(ui, 'E', "frame %d: no memory", i);
            return -1;
        }
        void *va = NULL;
        H.mem_map(PTR(d, FRM_MEM), &va);
        if (!va) { ui_log(ui, 'E', "frame %d: map failed", i); return -1; }
        U32(d, 0x28) = 2;                       /* NV12 */
        U32(d, 0x38) = TG_UI_W;
        U32(d, 0x3c) = TG_UI_H;
        U32(d, 0x40) = STRIDE;
        U32(d, 0x4c) = TG_UI_H;                 /* luma height */
        U32(d, 0x50) = LUMA;                    /* luma bytes */
        U32(d, 0x5c) = STRIDE;                  /* chroma stride */
        U32(d, 0x60) = LUMA;                    /* chroma offset */
        U32(d, 0x68) = TG_UI_H / 2;             /* chroma height */
        U32(d, 0x6c) = LUMA / 2;                /* chroma bytes */
        U32(d, 0xb0) = 2;                       /* planes */
        ui->desc[i] = d;
        ui->va[i] = va;
    }
    if (H.device_open("/dev/dji_display", &zero, &ui->dev) != 0 || H.display_open(ui->dev, &ui->disp, 0) != 0) {
        ui_log(ui, 'E', "display unavailable");
        return -1;
    }
    ui->plane = 4;                               /* VIDEO0 */
    if (H.aquire_plane(ui->disp, 6, &ui->plane) != 0) {
        ui_log(ui, 'E', "video plane busy (another app or live view?)");
        ui->disp = NULL;   /* no display_close: see screen_close */
        return -1;
    }
    /* without blending the plane stays "enabled, no input frame" and drops every frame */
    disp_blend_t b = { .enable = 1, .glb_alpha_en = 1, .glb_alpha_val = 255 };
    if (H.blending_set(ui->disp, ui->plane, &b) != 0) ui_log(ui, 'W', "blending_set failed");
    if (H.register_frame_cycle_callback(ui->disp, ui->plane, on_pop, ui) != 0) ui_log(ui, 'W', "no frame-cycle callback");
    return 0;
}

static void screen_close(tg_ui *ui) {
    if (ui->disp) {
        H.release_plane(ui->disp, ui->plane);
        /* no duss_hal_display_close: it dereferences NULL inside the HAL when the
         * HAL was initialised by this process (fw 01.00.1600); the process ends
         * right after and the kernel closes the display with its descriptors. */
        ui->disp = NULL;
        /* Frame memory and descriptors are not freed: duss_hal_mem_free after the
         * display was closed crashes inside the HAL (seen on fw 01.00.1600), and the
         * driver may still reference them. The process exits right after; the
         * kernel releases the buffers with its file descriptors. */
    }
}

int tg_ui_present(tg_ui *ui) {
    if (ui->canvas) return -1;
    ui_state_flush(ui);
    if (ui->popup) return popup_present(ui);
    if (!ui->disp) return -1;
    to_nv12(ui->px, ui->nv12);
    int slot = -1;
    for (int t = 0; t < 50 && slot < 0; t++) {   /* the display returns a frame once the next one shows */
        pthread_mutex_lock(&ui->mu);
        for (int i = 0; i < UI_FRAMES; i++) if (!ui->busy[i]) { slot = i; break; }
        if (slot >= 0) ui->busy[slot] = 1;
        pthread_mutex_unlock(&ui->mu);
        if (slot < 0) usleep(10000);
    }
    if (slot < 0) { ui_log(ui, 'W', "no free frame"); return -1; }
    memcpy(ui->va[slot], ui->nv12, FRAME_BYTES);
    if (H.push_frame(ui->disp, ui->plane, ui->desc[slot]) != 0) {
        pthread_mutex_lock(&ui->mu);
        ui->busy[slot] = 0;
        pthread_mutex_unlock(&ui->mu);
        ui_log(ui, 'W', "push_frame failed");
        return -1;
    }
    if (!ui->pushed++) ui_log(ui, 'I', "first frame on the video plane");
    return 0;
}

/* ---- device: where the canvas lies (canvas.h) --------------------------- */

static int g_canvas_video;          /* tg_ui_canvas_video */
static ui_canvas g_canvas_left;     /* of a screen that had the display: for the next one */

static void canvas_open(tg_ui *ui) {
    const size_t size = (size_t)TG_UI_W * TG_UI_H * 4;
    if (g_canvas_left.px) {
        ui->mem = g_canvas_left;
        g_canvas_left = (ui_canvas){ NULL, NULL };
        memset(ui->mem.px, 0, size);
    } else {
        const int video = g_canvas_video && hal_load() == 0 && H.mem_sync && H.mem_free && ion_open();
        const ui_canvas_hal hal = { H.mem_alloc, H.mem_map, H.mem_sync, H.mem_free };
        ui->mem = ui_canvas_take(video ? &hal : NULL, g_ion, UI_CANVAS_HEAP, size);
        if (video) ion_fds_private();
        if (g_canvas_video) ui_log(ui, 'I', "canvas in %s memory", ui->mem.mem ? "video" : "ordinary");
    }
    ui->px = ui->mem.px;
}

static void canvas_close(tg_ui *ui) {
    ui->px = NULL;
    /* see screen_close: with a display opened, the HAL has crashed when memory was freed */
    if (ui->mem.mem && ui->dev) { g_canvas_left = ui->mem; return; }
    const ui_canvas_hal hal = { H.mem_alloc, H.mem_map, H.mem_sync, H.mem_free };
    if (ui_canvas_give(&hal, &ui->mem) < 0) ui_log(ui, 'E', "the canvas could not be given back: its video memory is ours until the end");
}

void tg_ui_canvas_video(int on) { g_canvas_video = on; }

static int video_give(ui_canvas *mem) {
    const ui_canvas_hal hal = { H.mem_alloc, H.mem_map, H.mem_sync, H.mem_free };
    return ui_canvas_give(&hal, mem);
}

static ui_canvas video_take(tg_ui *ui, size_t size, int *fd) {
    ui_canvas none = { NULL, NULL };
    char p[TGC_PATH_MAX];
    if (!g_canvas_video || access(tgc_join(p, sizeof p, TG_PATH_CONFIG, TG_POPVIDEO_SWITCH), F_OK) != 0) return none;
    if (hal_load() < 0 || !H.mem_sync || !H.mem_free || !H.mem_get_fd || !ion_open()) return none;
    const ui_canvas_hal hal = { H.mem_alloc, H.mem_map, H.mem_sync, H.mem_free };
    ui_canvas c = ui_canvas_take(&hal, g_ion, UI_CANVAS_HEAP, size);
    ion_fds_private();
    /* its size is what core.display asks for, too */
    if (c.mem && H.mem_get_fd(c.mem, fd) == 0 && *fd >= 0 && fcntl(*fd, F_SETFD, FD_CLOEXEC) == 0 && lseek(*fd, 0, SEEK_END) >= (off_t)size) return c;
    ui_log(ui, 'W', "popup: not in video memory: %s", c.mem ? "it cannot be shared" : "too little is free");
    (void)ui_canvas_give(&hal, &c);
    *fd = -1;
    return none;
}

/* ---- device: GUI-hide lease (core.display) ----------------------------- */

static int lease_take(tg_ui *ui) {
    char p[TGC_PATH_MAX], ack[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_GUI_HIDE);
    tgc_join(ack, sizeof ack, TG_PATH_RUN, TG_FILE_GUI_HIDDEN);
    int fd = lock_file(p);
    if (fd < 0) {
        ui_log(ui, 'E', "GUI-hide lease unavailable (another app in front?)");
        return -1;
    }
    char b[16];
    int n = snprintf(b, sizeof b, "%d\n", (int)getpid());
    if (ftruncate(fd, 0) == 0) (void)!pwrite(fd, b, (size_t)n, 0);
    for (int i = 0; i < 100; i++) {              /* core.display checks every 20 ms */
        if (access(ack, F_OK) == 0) { ui->lease_fd = fd; return 0; }
        usleep(20000);
    }
    ui_log(ui, 'E', "the GUI did not hide (is a session with core.display running?)");
    unlink(p);
    close(fd);
    return -1;
}

static void lease_give(tg_ui *ui) {
    if (ui->lease_fd < 0) return;
    char p[TGC_PATH_MAX], ack[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_GUI_HIDE);
    tgc_join(ack, sizeof ack, TG_PATH_RUN, TG_FILE_GUI_HIDDEN);
    unlink(p);
    close(ui->lease_fd);
    ui->lease_fd = -1;
    for (int i = 0; i < 25 && access(ack, F_OK) == 0; i++) usleep(20000);
}

/* ---- device: RC Motion 3 ------------------------------------------------- */

/* DJI's uinput devices, found by name; dji_glasses creates them anew when it restarts. The other
 * two exist without a controller, so nothing is taken until the wheel's is there. */
static void motion_scan(tg_ui *ui) {
    static const char *const names[UI_MOTION_DEVS] = { TG_MOTION_TOUCH_DEV, TG_MOTION_BACK_DEV, TG_MOTION_WHEEL_DEV };
    int found[UI_MOTION_DEVS] = { -1, -1, -1 };
    for (int n = 0; n < 32; n++) {
        char p[64], name[80] = "";
        snprintf(p, sizeof p, "%s/event%d", TG_PATH_INPUT_DIR, n);
        int fd = open(p, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
        if (fd < 0) continue;
        int i = UI_MOTION_DEVS;
        if (ioctl(fd, EVIOCGNAME(sizeof name - 1), name) >= 0)
            for (i = 0; i < UI_MOTION_DEVS; i++)
                if (ui->motion_fd[i] < 0 && found[i] < 0 && !strcmp(name, names[i])) break;
        if (i == UI_MOTION_DEVS) close(fd);
        else found[i] = fd;
    }
    int present = ui->motion_fd[UI_MOTION_WHEEL] >= 0 || found[UI_MOTION_WHEEL] >= 0;
    for (int i = 0; i < UI_MOTION_DEVS; i++) {
        if (found[i] < 0) continue;
        if (!present) { close(found[i]); continue; }
        /* the hidden UI must not act on it; refused under enforcing */
        if (ioctl(found[i], EVIOCGRAB, 1) < 0 && !ui->grab_warned++) ui_log(ui, 'W', "no grab on %s: %s", names[i], strerror(errno));
        ui->motion_fd[i] = found[i];
        if (i == UI_MOTION_TOUCH) tgm_reset(&ui->touch);
    }
}

static void motion_drop(tg_ui *ui, int i) {
    if (ui->motion_fd[i] < 0) return;
    close(ui->motion_fd[i]);
    ui->motion_fd[i] = -1;
    if (i == UI_MOTION_BACK) ui->back_down_ms[1] = 0;   /* its release will not arrive */
    if (i == UI_MOTION_WHEEL) ui->held = 0;
}

static void motion_open(tg_ui *ui) {
    if (ui->motion_watch < 0) {
        ui->motion_watch = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
        /* IN_ATTRIB: a new node may only become readable after its creation */
        if (ui->motion_watch < 0 || inotify_add_watch(ui->motion_watch, TG_PATH_INPUT_DIR, IN_CREATE | IN_ATTRIB) < 0)
            ui_log(ui, 'W', "a controller connecting later is not seen: %s", strerror(errno));
    }
    motion_scan(ui);
}

static void motion_close(tg_ui *ui) {
    for (int i = 0; i < UI_MOTION_DEVS; i++) motion_drop(ui, i);
    if (ui->motion_watch >= 0) close(ui->motion_watch);
    ui->motion_watch = -1;
}

void ui_touch_cancel(tg_ui *ui) {
    struct input_event ev;
    if (ui->motion_fd[UI_MOTION_TOUCH] >= 0)
        while (read(ui->motion_fd[UI_MOTION_TOUCH], &ev, sizeof ev) == (ssize_t)sizeof ev) tgm_feed(&ui->touch, &ev);
    tgm_cancel(&ui->touch);
}

void tg_ui_motion(tg_ui *ui, int on) {
    if (ui->canvas) return;
    ui->motion = on;
    if (on) motion_open(ui);
    else motion_close(ui);
}

/* ---- device: buttons ----------------------------------------------------- */

static const struct { const char *dev; int code; int key; } KEYMAP[] = {
    { TG_KEY_UP_DEV, TG_KEY_UP_CODE, TG_UI_UP },       { TG_KEY_DOWN_DEV, TG_KEY_DOWN_CODE, TG_UI_DOWN },
    { TG_KEY_LEFT_DEV, TG_KEY_LEFT_CODE, TG_UI_LEFT }, { TG_KEY_RIGHT_DEV, TG_KEY_RIGHT_CODE, TG_UI_RIGHT },
    { TG_KEY_OK_DEV, TG_KEY_OK_CODE, TG_UI_OK },       { TG_KEY_BACK_DEV, TG_KEY_BACK_CODE, TG_UI_BACK },
};

static int keys_open(tg_ui *ui) {
    const char *devs[2] = { TG_KEY_BACK_DEV, TG_KEY_UP_DEV };
    for (int i = 0; i < 2; i++) {
        char p[64];
        snprintf(p, sizeof p, "%s/%s", TG_PATH_INPUT_DIR, devs[i]);
        ui->key_fd[i] = open(p, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
        if (ui->key_fd[i] < 0) { ui_log(ui, 'E', "cannot open %s: %s", p, strerror(errno)); return -1; }
        /* exclusive where the policy allows it (permissive, as sessions are); under
         * enforcing the grab is refused and core.display keeps the keys from the hidden UI */
        if (ioctl(ui->key_fd[i], EVIOCGRAB, 1) < 0) ui_log(ui, 'I', "no grab on %s (%s): core.display filters the UI's keys", p, strerror(errno));
    }
    if (ui->motion) motion_open(ui);
    return 0;
}

static void *key_close(void *fd) { close(*(int *)fd); return NULL; }

/* A grabbed device's keys go to everyone again as soon as its close starts, but the close takes the kernel
 * ~0.2 s: both at once, or a press just after the popup went is lost while the other one closes. */
static void keys_close(tg_ui *ui) {
    pthread_t t;
    int aside = ui->key_fd[0] >= 0 && pthread_create(&t, NULL, key_close, &ui->key_fd[0]) == 0;
    for (int i = aside; i < 2; i++) if (ui->key_fd[i] >= 0) close(ui->key_fd[i]);
    if (aside) pthread_join(t, NULL);
    ui->key_fd[0] = ui->key_fd[1] = -1;
    motion_close(ui);
}

/* The kernel notes the time of day, and that clock may be set meanwhile: then it is now */
static void pressed(tg_ui *ui, const struct input_event *ev) {
    struct timespec day, on;
    clock_gettime(CLOCK_REALTIME, &day);
    clock_gettime(CLOCK_MONOTONIC, &on);
    const int64_t ago = ((int64_t)day.tv_sec - (int64_t)ev->time.tv_sec) * 1000000 + day.tv_nsec / 1000 - (int64_t)ev->time.tv_usec;
    ui->pressed_us = (int64_t)on.tv_sec * 1000000 + on.tv_nsec / 1000 - (ago > 0 && ago < 10000000 ? ago : 0);
}

/* src: 0 the goggles' button, 1 the controller's; each holds on its own */
static int back_key(tg_ui *ui, int src, int value) {
    if (value == 1) ui->back_down_ms[src] = tgc_mono_ms();
    else if (value == 0 && ui->back_down_ms[src]) { ui->back_down_ms[src] = 0; return TG_UI_BACK; }
    return TG_UI_NONE;
}

/* A direction or the press went down (1), up (0) or repeats (2). k: what it means. Its key now, or TG_UI_NONE */
static int held_key(tg_ui *ui, int k, int code, int value) {
    if (value == 1) { ui->held = k; ui->held_code = code; ui->stale = 0; return k; }
    if (value == 0 && ui->held_code == code) ui->held = 0;
    return value == 2 && !ui->holds && !ui->stale && k != TG_UI_OK ? k : TG_UI_NONE;
}

static int motion_key(tg_ui *ui, int dev, const struct input_event *ev) {
    if (ev->type != EV_KEY) return TG_UI_NONE;
    if (dev == UI_MOTION_BACK) return ev->code == TG_MOTION_BACK_CODE ? back_key(ui, 1, ev->value) : TG_UI_NONE;
    if (ev->value == 1) {
        if (ev->code == TG_MOTION_CW_CODE) return TG_UI_DOWN;
        if (ev->code == TG_MOTION_CCW_CODE) return TG_UI_UP;
    }
    if (ev->code == TG_MOTION_CLICK_CODE) return held_key(ui, TG_UI_OK, ev->code, ev->value);
    if (ev->code == TG_MOTION_UP_CODE) return held_key(ui, TG_UI_UP, ev->code, ev->value);
    if (ev->code == TG_MOTION_DOWN_CODE) return held_key(ui, TG_UI_DOWN, ev->code, ev->value);
    if (ev->code == TG_MOTION_LEFT_CODE) return held_key(ui, TG_UI_LEFT, ev->code, ev->value);
    if (ev->code == TG_MOTION_RIGHT_CODE) return held_key(ui, TG_UI_RIGHT, ev->code, ev->value);
    return TG_UI_NONE;
}

/* the press that opened us */
static int just_opened(tg_ui *ui, int back) {
    if (tgc_mono_ms() - ui->opened_ms >= 400 || (back && ui->early_back)) return 0;
    ui->st_dropped++;
    ui_state_flush(ui);
    return 1;
}

static int motion_read(tg_ui *ui, int dev) {
    struct input_event ev;
    int moved = 0;
    while (read(ui->motion_fd[dev], &ev, sizeof ev) == (ssize_t)sizeof ev) {
        if (dev == UI_MOTION_TOUCH) {
            int r = tgm_feed(&ui->touch, &ev);
            moved |= r & TGM_MOVE;
            if (!(r & TGM_CLICK) || just_opened(ui, 0)) continue;
            int k = pointer_event(ui, ui->touch.press_x, ui->touch.press_y, 1);
            if (k != TG_UI_NONE) { pressed(ui, &ev); return k; }       /* the trigger */
        } else {
            if (ev.type == EV_SYN && ev.code == SYN_DROPPED) ui->held = 0;
            if (ev.type != EV_KEY || just_opened(ui, dev == UI_MOTION_BACK && ev.code == TG_MOTION_BACK_CODE)) continue;
            int k = motion_key(ui, dev, &ev);
            if (k != TG_UI_NONE) { pressed(ui, &ev); return k; }
        }
    }
    /* once per batch: the pointer reports 200 times a second, a redraw takes longer */
    return moved ? pointer_event(ui, ui->touch.x, ui->touch.y, 0) : TG_UI_NONE;
}

/* We were silent, core.display took the popup off the screen, and it is not back yet: whatever is pressed is for DJI's menu, which
 * gets it too. The file goes only after the menu has lost the buttons again. 1: it was so, and all of it is dropped */
static int keys_not_ours(tg_ui *ui) {
    char p[TGC_PATH_MAX];
    if (!ui->popup || access(tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_POPUP_OFF), F_OK) != 0) return 0;
    struct input_event ev;
    for (int i = 0; i < 2; i++)
        while (read(ui->key_fd[i], &ev, sizeof ev) == (ssize_t)sizeof ev) {}
    for (int i = 0; i < UI_MOTION_DEVS; i++)
        if (i != UI_MOTION_TOUCH && ui->motion_fd[i] >= 0)
            while (read(ui->motion_fd[i], &ev, sizeof ev) == (ssize_t)sizeof ev) {}
    ui_touch_cancel(ui);
    ui->held = 0;
    ui->back_down_ms[0] = ui->back_down_ms[1] = 0;
    if (!ui->stale) ui_log(ui, 'W', "popup: off the screen for a while: what was pressed meanwhile is not acted on");
    ui->stale = 1;
    return 1;
}

static int key_next(tg_ui *ui, int timeout_ms) {
    int64_t end = timeout_ms < 0 ? -1 : tgc_mono_ms() + timeout_ms;
    const char *devs[2] = { TG_KEY_BACK_DEV, TG_KEY_UP_DEV };
    while (!g_stop) {
        int64_t now = ui->waited_ms = tgc_mono_ms();
        first_counts(ui);
        if (popup_gone(ui)) return TG_UI_EXIT;
        if (now - ui->served_ms >= 50) {         /* not at the pointer's rate */
            answer_screencap(ui);
            ui_state_poll(ui);
            ui->served_ms = now;
        }
        for (int i = 0; i < 2; i++)
            if (ui->back_down_ms[i] && now - ui->back_down_ms[i] >= 1500) {
                ui->back_down_ms[0] = ui->back_down_ms[1] = 0;
                return UI_KEY_BACK_HELD;
            }
        if (end >= 0 && now >= end) return TG_UI_NONE;
        struct pollfd pf[4 + UI_MOTION_DEVS] = { { ui->key_fd[0], POLLIN, 0 }, { ui->key_fd[1], POLLIN, 0 },
                                                 { ui->motion_watch, POLLIN, 0 } };
        struct pollfd *const wake = &pf[3 + UI_MOTION_DEVS];
        *wake = (struct pollfd){ ui->wake - 1, POLLIN, 0 };
        for (int i = 0; i < UI_MOTION_DEVS; i++) pf[3 + i] = (struct pollfd){ ui->motion_fd[i], POLLIN, 0 };
        int wait = end >= 0 && end - now < 100 ? (int)(end - now) : 100;
        int r = poll(pf, 4 + UI_MOTION_DEVS, wait);
        if (r < 0 && errno != EINTR) return TG_UI_EXIT;
        if (r <= 0) continue;
        const int gone = (pf[0].revents | pf[1].revents) & (POLLERR | POLLHUP | POLLNVAL);
        if (!gone && keys_not_ours(ui)) {
            if (wake->revents) return TG_UI_NONE;
            continue;
        }
        for (int i = 0; i < 2; i++) {
            if (pf[i].revents & (POLLERR | POLLHUP | POLLNVAL)) return TG_UI_EXIT;
            if (!(pf[i].revents & POLLIN)) continue;
            struct input_event ev;
            while (read(ui->key_fd[i], &ev, sizeof ev) == (ssize_t)sizeof ev) {
                if (ev.type == EV_SYN && ev.code == SYN_DROPPED) ui->held = 0;      /* its release may be among what was lost */
                if (ev.type != EV_KEY || just_opened(ui, i == 0 && ev.code == TG_KEY_BACK_CODE)) continue;
                for (size_t k = 0; k < sizeof KEYMAP / sizeof KEYMAP[0]; k++) {
                    if (strcmp(KEYMAP[k].dev, devs[i]) || KEYMAP[k].code != ev.code) continue;
                    if (KEYMAP[k].key == TG_UI_BACK) {
                        if (back_key(ui, 0, ev.value)) { pressed(ui, &ev); return TG_UI_BACK; }
                    } else if (held_key(ui, KEYMAP[k].key, ev.code, ev.value)) { pressed(ui, &ev); return KEYMAP[k].key; }
                }
            }
        }
        int rescan = 0;
        for (int i = 0; i < UI_MOTION_DEVS; i++) {
            if (pf[3 + i].revents & (POLLERR | POLLHUP | POLLNVAL)) {   /* dji_glasses restarted */
                motion_drop(ui, i);
                if (i == UI_MOTION_WHEEL) {      /* no controller: let the others go */
                    motion_drop(ui, UI_MOTION_TOUCH);
                    motion_drop(ui, UI_MOTION_BACK);
                }
                rescan = 1;
            } else if (pf[3 + i].revents & POLLIN) {
                int k = motion_read(ui, i);
                if (k != TG_UI_NONE) return k;
            }
        }
        if (pf[2].revents & POLLIN) {
            char buf[512];
            while (read(ui->motion_watch, buf, sizeof buf) > 0) {}
            rescan = 1;
        }
        if (rescan) motion_scan(ui);
        if (wake->revents) return TG_UI_NONE;    /* the buttons came first */
    }
    return TG_UI_EXIT;
}

#else
/* ---- host builds: frames to files, keys from $TG_UI_KEYS ------------------ */

static int screen_open(tg_ui *ui) { (void)ui; return 0; }
static void screen_close(tg_ui *ui) { (void)ui; }
static void canvas_open(tg_ui *ui) { ui->mem = ui_canvas_take(NULL, NULL, "", (size_t)TG_UI_W * TG_UI_H * 4); ui->px = ui->mem.px; }
static void canvas_close(tg_ui *ui) { (void)ui_canvas_give(NULL, &ui->mem); ui->px = NULL; }
void tg_ui_canvas_video(int on) { (void)on; }

/* For tests: a file without a name in place of video memory. $TG_UI_VIDEO: how many bytes it has at most */
static int video_give(ui_canvas *mem) {
    const int fd = (int)(intptr_t)mem->mem - 1;
    struct stat st;
    const int r = fstat(fd, &st) == 0 && munmap(mem->px, (size_t)st.st_size) == 0 ? close(fd) : -1;
    *mem = (ui_canvas){ NULL, NULL };
    return r;
}
static ui_canvas video_take(tg_ui *ui, size_t size, int *fd) {
    (void)ui;
    const char *most = getenv("TG_UI_VIDEO");
#ifdef __linux__
    if (most && size <= strtoull(most, NULL, 10) && (*fd = (int)syscall(SYS_memfd_create, "video", 1u)) >= 0) {
        void *m = ftruncate(*fd, (off_t)size) == 0 ? mmap(NULL, size, PROT_READ | PROT_WRITE, MAP_SHARED, *fd, 0) : MAP_FAILED;
        if (m != MAP_FAILED) return (ui_canvas){ m, (void *)(intptr_t)(*fd + 1) };
        close(*fd);
    }
#endif
    (void)most; (void)size;
    *fd = -1;
    return (ui_canvas){ NULL, NULL };
}
static int lease_take(tg_ui *ui) { ui->lease_fd = -1; return 0; }
static void lease_give(tg_ui *ui) { (void)ui; }
static int keys_open(tg_ui *ui) { (void)ui; return 0; }
static void keys_close(tg_ui *ui) { (void)ui; }
void tg_ui_motion(tg_ui *ui, int on) { (void)ui; (void)on; }
void ui_touch_cancel(tg_ui *ui) { (void)ui; }

/* a key's name, HOLD@name and LET, or the pointer: POINT@x:y and CLICK@x:y */
static int token_key(tg_ui *ui, const char *tok) {
    static const char *names[] = { "", "UP", "DOWN", "LEFT", "RIGHT", "OK", "BACK", "EXIT" };
    int x, y;
    if (sscanf(tok, "POINT@%d:%d", &x, &y) == 2) return pointer_event(ui, x, y, 0);
    if (sscanf(tok, "CLICK@%d:%d", &x, &y) == 2) return pointer_event(ui, x, y, 1);
    if (!strcmp(tok, "LET")) { ui->held = 0; return TG_UI_NONE; }
    if (!strncmp(tok, "HOLD@", 5)) { ui->held = token_key(ui, tok + 5); return ui->held; }
    for (int i = 1; i < 8; i++) if (!strcmp(tok, names[i])) return i == TG_UI_EXIT ? UI_KEY_BACK_HELD : i;
    return TG_UI_NONE;
}

int tg_ui_present(tg_ui *ui) {
    if (ui->canvas) return -1;
    ui_state_flush(ui);
    if (ui->popup) popup_present(ui);
    const char *pat = getenv("TG_UI_DUMP");      /* e.g. /tmp/x/frame-%03d.ppm */
    ui->pushed++;
    if (!pat) return 0;
    char p[512];
    snprintf(p, sizeof p, pat, ui->dump_n++);
    FILE *f = fopen(p, "wb");
    if (!f) return -1;
    fprintf(f, "P6\n%d %d\n255\n", TG_UI_W, TG_UI_H);
    for (size_t i = 0; i < (size_t)TG_UI_W * TG_UI_H; i++) {
        uint8_t rgb[3] = { (uint8_t)(ui->px[i] >> 16), (uint8_t)(ui->px[i] >> 8), (uint8_t)ui->px[i] };
        fwrite(rgb, 1, 3, f);
    }
    fclose(f);
    return 0;
}

/* TIMEOUT in $TG_UI_KEYS is a wait that ran out: TG_UI_NONE when the app waits with a timeout,
 * skipped when it waits forever (such a wait never runs out). */
static int key_next(tg_ui *ui, int timeout_ms) {
    if (popup_gone(ui)) return TG_UI_EXIT;
    static char *keys, *pos;
    answer_screencap(ui);
    if (!keys) { const char *k = getenv("TG_UI_KEYS"); keys = strdup(k ? k : ""); pos = keys; }
    if (!strcmp(keys, "-")) {   /* one key per line on stdin, as they come (host tests of tg ui) */
        static char line[32];
        static size_t len;
        int64_t end = timeout_ms < 0 ? -1 : tgc_mono_ms() + timeout_ms;
        while (!g_stop) {
            ui_state_poll(ui);
            int wait = end < 0 ? 100 : (int)(end - tgc_mono_ms());
            if (end >= 0 && wait <= 0) return TG_UI_NONE;
            struct pollfd pf[2] = { { 0, POLLIN, 0 }, { ui->wake - 1, POLLIN, 0 } };
            if (poll(pf, 2, wait > 100 ? 100 : wait) <= 0) continue;
            if (!pf[0].revents) return TG_UI_NONE;
            char ch;
            if (read(0, &ch, 1) != 1) return TG_UI_EXIT;
            if (ch != '\n') { if (len < sizeof line - 1) line[len++] = ch; continue; }
            line[len] = 0;
            len = 0;
            int k = token_key(ui, line);
            if (k != TG_UI_NONE) return k;
        }
        return TG_UI_EXIT;
    }
    while (!g_stop && pos && *pos) {
        char *tok = pos;
        pos = strchr(pos, ',');
        if (pos) *pos++ = 0;
        if (!strcmp(tok, "TIMEOUT") && timeout_ms >= 0) return TG_UI_NONE;
        int k = token_key(ui, tok);
        if (k != TG_UI_NONE) return k;
    }
    return TG_UI_EXIT;
}
#endif

/* keys counts the keys handed to the app; written when it next waits, it says the last one was handled */
int tg_ui_key(tg_ui *ui, int timeout_ms) {
    if (ui->canvas) return TG_UI_EXIT;           /* no buttons: waiting would block until killed */
    ui_state_flush(ui);
    int k = key_next(ui, timeout_ms);
    if (k == UI_KEY_BACK_HELD) {
        tg_ui_key_sound(ui, TG_UI_BACK);
        k = TG_UI_EXIT;
    } else tg_ui_key_sound(ui, k == TG_UI_CLICK && ui->hit.zone != TG_UI_CARD ? TG_UI_OK : k);
    if (k != TG_UI_NONE && k != TG_UI_POINT) {
        ui->st_keys++;
        if (k != TG_UI_CLICK) pointer_rest(ui);
    }
    return k;
}

void tg_ui_wake(tg_ui *ui, int fd) { ui->wake = fd < 0 ? 0 : fd + 1; }

int tg_ui_held(tg_ui *ui) { ui->holds = 1; return ui->held; }

int64_t tg_ui_pressed_us(const tg_ui *ui) { return ui->pressed_us; }

void tg_ui_key_sound(tg_ui *ui, int k) {
    if (ui->key_sounds && k >= TG_UI_UP && k <= TG_UI_BACK) {
        int ok = display_send(ui, 's');
        if (!ok && !ui->sound_warned) {
            const char *why = strerror(errno);
#ifdef TG_HOST
            fprintf(stderr, "%s: button sounds unavailable: %s\n", ui->app, why);
#else
            ui_log(ui, 'W', "button sounds unavailable: %s", why);
#endif
            ui->sound_warned = 1;
        } else if (ok) ui->sound_warned = 0;
    }
}

void tg_ui_key_sounds(tg_ui *ui) { ui->key_sounds = 1; }
void tg_ui_early_back(tg_ui *ui) { ui->early_back = 1; }

/* ---- open / close -------------------------------------------------------- */

static void first_frame(tg_ui *ui, tg_ui_draw draw, void *ctx) {
    if (draw) { draw(ui, ctx); return; }
    tg_ui_message(ui, "", NULL);
    tg_ui_present(ui);
}

static tg_ui *open_common(const char *app, int popup, int x, int y, int w, int h, uint32_t wish, tg_ui_draw draw, void *ctx) {
    tg_ui *ui = calloc(1, sizeof *ui);
    if (!ui) return NULL;
    ui->pop_x = x; ui->pop_y = y; ui->pop_w = w; ui->pop_h = h;
    ui->wish = wish;
    snprintf(ui->app, sizeof ui->app, "%s", app ? app : "ui");
    ui->lease_fd = ui->key_fd[0] = ui->key_fd[1] = ui->popup_fd = ui->popup_lock = ui->sound_fd = -1;
#ifndef TG_HOST
    for (int i = 0; i < UI_MOTION_DEVS; i++) ui->motion_fd[i] = -1;
    ui->motion_watch = -1;
    ui->motion = 1;
    tgm_reset(&ui->touch);
#endif
    pthread_mutex_init(&ui->mu, NULL);
    ui->opened_ms = tgc_mono_ms();
    signal(SIGTERM, on_stop);
    signal(SIGINT, on_stop);
    signal(SIGHUP, SIG_IGN);

    char fonts[TGC_PATH_MAX];
    const char *fe = getenv("TG_UI_FONTS");      /* host previews: the repo's font dir */
    if (fe && *fe) snprintf(fonts, sizeof fonts, "%s", fe);
    else tgc_join(fonts, sizeof fonts, tgc_current_dir(), TG_FILE_UI_FONTS);
    canvas_open(ui);
    ui->clip = (ui_box){ 0, 0, TG_UI_W, TG_UI_H };
    if (!ui->px || ui_fonts_load(ui, fonts) < 0) goto fail;
    tg_ui_load_palette(ui);   /* the theme in force, for programs that never poll the file */
    if (popup) {
        /* the UI shows the card over itself; wait for core.display to say so */
        int rc = popup_open(ui);
        if (rc == -2) goto fail;
        if (rc == 0) {
            if (popup == 2) tg_ui_present(ui);   /* a bar: nothing yet */
            else first_frame(ui, draw, ctx);
#ifdef TG_HOST
            int ok = 1;
#else
            int ok = 0;
            /* its answer is a file, and creating one has taken over 1 s with the storage busy (after an install) */
            for (int i = 0; i < 1500 && !(ok = popup_shown()); i++) {
                life_beat(ui->life);
                if (popup_look(ui)) (void)popup_present(ui);
                usleep(2000);
            }
#endif
            if (ok && keys_open(ui) == 0) {
                ui_log(ui, 'I', "popup in front");
                ui->st_live = 1;
                ui_state_flush(ui);
                return ui;
            }
            keys_close(ui);
            ui_log(ui, 'W', "core.display did not show the popup%s", popup == 2 ? "" : ": full screen instead");
        }
        popup_close(ui);
        if (popup == 2) goto fail;
        ui->pushed = 0;
    }
#ifndef TG_HOST
    ui->nv12 = malloc(FRAME_BYTES);
    if (!ui->nv12) goto fail;
#endif
    if (screen_open(ui) < 0) goto fail;
    /* our first frame goes under the GUI before the GUI hides: no flash of the video plane */
    first_frame(ui, draw, ctx);
    /* a drawn first frame is the content: without it there is nothing to show. The empty one may fail, the app
     * draws its own next (Analog's channel list must open: it ends the search that was started for it) */
    if ((draw && !ui->pushed) || lease_take(ui) < 0 || keys_open(ui) < 0) goto fail;
    ui_log(ui, 'I', "in front");
    ui->st_live = 1;
    ui_state_flush(ui);
    return ui;
fail:
    tg_ui_close(ui);
    return NULL;
}

tg_ui *tg_ui_open_canvas(const char *app) {
    tg_ui *ui = calloc(1, sizeof *ui);
    if (!ui) return NULL;
    snprintf(ui->app, sizeof ui->app, "%s", app ? app : "ui");
    ui->canvas = 1;
    ui->lease_fd = ui->key_fd[0] = ui->key_fd[1] = ui->popup_fd = ui->popup_lock = ui->sound_fd = -1;
#ifndef TG_HOST
    for (int i = 0; i < UI_MOTION_DEVS; i++) ui->motion_fd[i] = -1;
    ui->motion_watch = -1;
#endif
    pthread_mutex_init(&ui->mu, NULL);
    ui->opened_ms = tgc_mono_ms();
    char fonts[TGC_PATH_MAX];
    const char *fe = getenv("TG_UI_FONTS");
    if (fe && *fe) snprintf(fonts, sizeof fonts, "%s", fe);
    else tgc_join(fonts, sizeof fonts, tgc_current_dir(), TG_FILE_UI_FONTS);
    /* ordinary memory: only the lines that are drawn on are ever used */
    ui->mem = ui_canvas_take(NULL, NULL, "", (size_t)TG_UI_W * TG_UI_H * 4);
    ui->px = ui->mem.px;
    ui->clip = (ui_box){ 0, 0, TG_UI_W, TG_UI_H };
    if (ui->px && ui_fonts_load(ui, fonts) == 0) return ui;
    tg_ui_close(ui);
    return NULL;
}

tg_ui *tg_ui_open(const char *app) { return open_common(app, 0, POP_X, POP_Y, POP_W, POP_H, 0, NULL, NULL); }
tg_ui *tg_ui_open_popup(const char *app) { return tg_ui_open_popup_drawn(app, NULL, NULL); }
tg_ui *tg_ui_open_popup_drawn(const char *app, tg_ui_draw draw, void *ctx) {
    return open_common(app, 1, POP_X, POP_Y, POP_W, POP_H, 0, draw, ctx);
}

tg_ui *tg_ui_open_popup_at(const char *app, int x, int y, int w, int h) { return tg_ui_open_popup_for(app, x, y, w, h, 0); }

tg_ui *tg_ui_open_popup_for(const char *app, int x, int y, int w, int h, uint32_t wish) {
    if (w <= 0 || h <= 0 || x < 0 || y < 0 || x > TG_UI_W - w || y > TG_UI_H - h) return NULL;
    return open_common(app, 2, x, y, w, h, wish, NULL, NULL);
}

void tg_ui_hung_end(tg_ui *ui) { if (ui && ui->life) __atomic_store_n(&ui->life->how, TG_LIFE_END, __ATOMIC_RELAXED); }
void tg_ui_promise(tg_ui *ui, int ms) {
    if (!ui) return;
    first_counts(ui);
    life_promise(ui->life, ms);
}

void tg_ui_hide(tg_ui *ui) {
    if (!ui || !ui->popup) return;
    popup_close(ui);
    /* core.display drops its answer as it removes the card; bounded, should it be gone */
    for (int i = 0; i < 250 && popup_shown(); i++) usleep(2000);
}

void tg_ui_close(tg_ui *ui) {
    if (!ui) return;
    popup_close(ui);             /* before the buttons, which take long: the card is gone meanwhile */
    st_write(ui, 0);
    keys_close(ui);
    if (ui->sound_fd >= 0) close(ui->sound_fd);
    lease_give(ui);              /* the GUI comes back on top first */
    screen_close(ui);
    ui_log(ui, 'I', "closed");
    ui_fonts_free(ui);
    canvas_close(ui);
    free(ui->nv12);
    free(ui->st_view); free(ui->st_modal); free(ui->st_last); free(ui->st_out);
    free(ui);
}
