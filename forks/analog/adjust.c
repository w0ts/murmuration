/*
 * adjust — brightness, contrast and colour of the analog picture, seen as they change.
 *
 * A page of the quick bar (quickbar.c): a bar at the foot of the screen over the live picture. Four cameras have a set each;
 * which one is in use is chosen here, the goggles cannot tell cameras apart. Every change goes to the viewer at once
 * (view/hud.c listens) and, a moment after the last one or when the bar closes before that, into picture.conf in the
 * analog dir, which the viewer reads when a picture starts. A thread of its own writes it: flash can take long, and the
 * keys do not wait for it.
 *
 * Others write picture.conf too: a save reads it again and changes only what was changed here. One that cannot be read is
 * never written over: until it can be, the keys change nothing, and it is tried again. Of a damaged one there is a copy beside it first.
 *
 * Left/Right choose, Up/Down change, OK on Reset takes this camera's set back to the picture as received. Back closes;
 * so does IDLE_MS without a key.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sys/file.h>
#include <unistd.h>

#include "adjust_draw.h"
#include "beside.h"
#include "dgram.h"
#include "tgc.h"

#define IDLE_MS 30000
#define SAVE_MS 1500            /* after the last change: not one write to flash for every step */
#define AGAIN_MS 5000           /* after one that failed */

#define UNREAD "Settings not readable"

static char g_path[TGC_PATH_MAX];
static tone_file_t g_set;               /* the page's */
static tone_file_t g_was;               /* the file's, when it was last read or written: what differs in g_set was changed here */
static int g_unsaved;                   /* g_set is not on flash, nor on its way there */
static int g_unread;                    /* the file cannot be read: g_set says nothing */
static const char *g_why = "";          /* what to say of a save that failed */

/* The file's values; *damaged: more is in it than those. The open file, -2: there is none, -1: not to be read, with errno */
static int load(tone_file_t *t, int *damaged)
{
    char text[1024];
    size_t got = 0;
    ssize_t r;
    memset(t, 0, sizeof *t);
    *damaged = 0;
    const int fd = open(g_path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno == ENOENT ? -2 : -1;
    while ((r = read(fd, text + got, sizeof text - got)) > 0 || (r < 0 && errno == EINTR))
        if (r > 0 && (got += (size_t)r) == sizeof text) break;
    if (r < 0) {
        const int err = errno;
        close(fd);
        errno = err;
        return -1;
    }
    const int too_long = got == sizeof text, cut = got && text[got - 1] != '\n';        /* a whole one ends with its line */
    if (too_long) while (got && text[got - 1] != '\n') got--;
    if (got == sizeof text) got--;
    text[got] = 0;
    for (size_t i = 0; i < got; i++) if (!text[i]) text[i] = '?';      /* its line is not understood, those behind it are */
    *damaged = tone_parse(t, text) > 0 || too_long || cut;
    return fd;
}

static void page_load(void)
{
    int damaged;
    const int fd = load(&g_set, &damaged);
    g_unread = fd == -1;
    if (g_unread) tgc_log('W', "analog", "adjust: %s not readable: %s", TONE_FILE, strerror(errno));
    if (fd >= 0) close(fd);
    g_was = g_set;
}

/* In `to` what differs between `was` and `now` */
static void merge(tone_file_t *to, const tone_file_t *was, const tone_file_t *now)
{
    if (now->camera != was->camera) to->camera = now->camera;
    for (int i = 0; i < TONE_CAMERAS; i++) {
        const tone_set_t *w = &was->set[i], *n = &now->set[i];
        if (n->bright != w->bright) to->set[i].bright = n->bright;
        if (n->contrast != w->contrast) to->set[i].contrast = n->contrast;
        if (n->colour != w->colour) to->set[i].colour = n->colour;
    }
}

/* A lock of its own: a slow write must not hold up who waits for the one of analog.cmd (files_lock.h), the picture's program.
 * Half a second at most; -1 with errno */
static int lock_take(void)
{
    char dir[TGC_PATH_MAX], p[TGC_PATH_MAX];
    tgc_mkdirs(tgc_join(dir, sizeof dir, TG_PATH_RUN, "analog"), 0755);
    const int fd = open(tgc_join(p, sizeof p, TG_PATH_RUN, "analog/picture.lock"), O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    for (int i = 0; i < 50; i++) {
        if (flock(fd, LOCK_EX | LOCK_NB) == 0) return fd;
        usleep(10000);
    }
    close(fd);
    errno = EWOULDBLOCK;
    return -1;
}

/* One at a time. The thread has a copy of its own; done is atomic: 0 it is still at it, 1 done, -1 failed */
static struct {
    pthread_t th;
    int runs, done, only_load;
    tone_file_t was, t, file;           /* what the page knew of the file, the page's, and what is in the file now */
    const char *why;
} W;

static int print_to_file(void)
{
    char text[128];
    const int n = tone_print(text, sizeof text, &W.file);
    if (n <= 0) { errno = EOVERFLOW; return -1; }
    return tgc_write_atomic(g_path, text, (size_t)n, 0644);
}

static int save_locked(void)
{
    char copy[TGC_PATH_MAX + 16];
    int damaged;
    const int fd = load(&W.file, &damaged);
    if (fd == -1) { W.why = UNREAD; return -1; }
    int r = 0;
    if (!W.only_load) {
        merge(&W.file, &W.was, &W.t);
        r = damaged ? beside_copy(g_path, fd, copy, sizeof copy) : 0;
        if (damaged && r == 0 && *copy) tgc_log('W', "analog", "adjust: %s was damaged, a copy is in %s", g_path, copy);
        if (r == 0) r = print_to_file();
    }
    const int err = errno;
    if (fd >= 0) close(fd);
    errno = err;
    return r;
}

static int save(void)
{
    W.why = "Could not be saved";
    const int lock = W.only_load ? -1 : lock_take();
    const int r = lock >= 0 || W.only_load ? save_locked() : -1;
    if (r != 0) tgc_log('W', "analog", "adjust: %s: %s", W.why, strerror(errno));
    if (lock >= 0) close(lock);
    return r;
}

static void *writer(void *arg)
{
    (void)arg;
    const int r = save() == 0 ? 1 : -1;
    __atomic_store_n(&W.done, r, __ATOMIC_RELEASE);
    return NULL;
}

static void begin(int only_load)
{
    W.only_load = only_load;
    W.was = g_was;
    W.t = g_set;
    W.done = 0;
    W.runs = pthread_create(&W.th, NULL, writer, NULL) == 0;
    if (!W.runs) W.done = save() == 0 ? 1 : -1;         /* no thread: here, then */
}
static void save_begin(void) { begin(0); g_unsaved = 0; }
static void load_begin(void) { begin(1); }              /* once more, one that could not be read */

/* The end of either, 0 while it is under way (wait: until it is not). To be asked while one is */
static int save_end(int wait)
{
    if (!wait && !__atomic_load_n(&W.done, __ATOMIC_ACQUIRE)) return 0;
    if (W.runs) pthread_join(W.th, NULL);
    W.runs = 0;
    const int r = W.done;
    W.done = 0;
    if (r < 0) {
        g_why = W.why;
        if (!W.only_load) g_unsaved = 1;
        return r;
    }
    tone_file_t now = W.file;
    if (!W.only_load) merge(&now, &W.t, &g_set);        /* the keys since */
    g_set = now;
    g_was = W.file;
    g_unread = 0;
    return r;
}

/* The viewer hears the values in use. What to say when there is none */
static const char *tell(int fd)
{
    if (g_unread) return UNREAD;
    const uint32_t w = tone_pack(g_set.set[g_set.camera]);
    return dgram_send(fd, TONE_SOCKET, &w, sizeof w) ? NULL : "No analog picture to show it on";
}

static int g_saving;                    /* a save is under way */

void adjust_page(tg_ui *ui)
{
    char dir[TGC_PATH_MAX];
    tgc_path(dir, sizeof dir, TG_PATH_ANALOG_DIR);
    tgc_join(g_path, sizeof g_path, dir, TONE_FILE);
    page_load();

    const int out = dgram_open();
    int focus = AD_BRIGHT;
    const char *note = g_unread ? UNREAD : NULL;
    int64_t last = tgc_mono_ms(), next = last + (g_unread ? SAVE_MS : 0);       /* next: when to save, or to read once more */
    adjust_draw(ui, &g_set, focus, note);
    tg_ui_present(ui);
    for (;;) {
        const int k = tg_ui_key(ui, g_saving ? 50 : 250);
        const int64_t now = tgc_mono_ms();
        if (k == TG_UI_BACK || k == TG_UI_EXIT) break;
        int changed = 0, draw = k != TG_UI_NONE;
        switch (k) {
        case TG_UI_LEFT: if (focus > 0) focus--; break;
        case TG_UI_RIGHT: if (focus < AD_TILES - 1) focus++; break;
        case TG_UI_UP: changed = !g_unread && adjust_step(&g_set, focus, 1); break;
        case TG_UI_DOWN: changed = !g_unread && adjust_step(&g_set, focus, -1); break;
        case TG_UI_OK: if (focus == AD_RESET) changed = !g_unread && adjust_reset(&g_set); break;
        }
        if (k != TG_UI_NONE) last = now;
        if (changed) {
            g_unsaved = 1;
            next = now + SAVE_MS;
            note = tell(out);
        }
        const int end = g_saving ? save_end(0) : 0;
        if (end) {
            g_saving = 0;
            /* told once more: a picture that began since the change has read the file as it was before */
            note = tell(out);
            if (end < 0) { note = g_why; next = now + AGAIN_MS; }
            draw = 1;
        }
        if ((g_unsaved || g_unread) && !g_saving && now >= next) {
            if (g_unread) load_begin();
            else save_begin();
            g_saving = 1;
        }
        if (now - last > IDLE_MS) break;
        if (draw) { adjust_draw(ui, &g_set, focus, note); tg_ui_present(ui); }
    }
    const tone_set_t *s = &g_set.set[g_set.camera];
    tgc_log('I', "analog", "adjust: camera %d: brightness %d, contrast %d, colour %d", g_set.camera + 1, s->bright, s->contrast, s->colour);
    if (out >= 0) close(out);
}

/* The page's last values, after the card is gone: nobody waits for the flash any more */
void adjust_finish(void)
{
    const int saving = g_saving;
    if (saving) save_end(1);
    g_saving = 0;
    if (g_unread || (!g_unsaved && !saving)) { g_unsaved = 0; return; }
    if (g_unsaved) { save_begin(); save_end(1); }
    g_unsaved = 0;
    const int out = dgram_open();
    tell(out);
    if (out >= 0) close(out);
}
