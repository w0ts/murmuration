/*
 * fpvos_power_keep.c: see fpvos_power_keep.h.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_power_ask.h"
#include "fpvos_power_files.h"
#include "fpvos_power_keep.h"
#include "fpvos_session.h"

#define SLOTS    65   /* the bandwidth, and so many air units in one session */
#define CONNS    16
#define ASKERS   64   /* and what each has asked for: its numbers count for each air unit by itself, and for the bandwidth */
#define READ_MS  1000
#define WORD_LEN 4096u

/* ---- what is held. Only the main thread changes `h`; the lock is for what the storing thread needs ---- */

typedef struct {
    int        used;
    uint8_t    air[4];
    fpvos_held h;
    int        disk;              /* what its file has (fpvos_files_store()): the storing thread's */
    unsigned   want, doing, done; /* the choice that counts, the one being stored, the last one that was: numbers of g_choice, 0: none */
    int        ok;                /* of `done` */
} held_slot;

static held_slot g_slot[SLOTS]; /* 0: the bandwidth */
static int       g_cur;         /* the air unit linked last, 0: none since the session began */
static int       g_linked;
static unsigned  g_choice;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t  g_cv = PTHREAD_COND_INITIALIZER;
static int g_wake[2] = { -1, -1 }; /* the storing thread has ended with one */
static int g_storing;              /* it runs */

static int slot_kept(int i) {
    pthread_mutex_lock(&g_mu);
    const held_slot *s = &g_slot[i];
    const int kept = !s->want ? FPVOS_KEPT_NEVER : s->want != s->done ? FPVOS_KEPT_SAVING : s->ok ? FPVOS_KEPT_SAVED : FPVOS_KEPT_NOT;
    pthread_mutex_unlock(&g_mu);
    return kept;
}

static void slot_begin(int i, const uint8_t *air, const fpvos_held *h, int has_file) {
    held_slot s = { .used = 1, .h = *h, .disk = has_file == 1 ? h->value : -1, .ok = 1 };
    if (air) memcpy(s.air, air, 4u);
    if (has_file == 1) s.want = s.done = ++g_choice;
    pthread_mutex_lock(&g_mu);
    g_slot[i] = s;
    pthread_mutex_unlock(&g_mu);
}

/* An air unit that is known: by this session, or by its file. unknown_too: one that never was. 0: none, or there are too many */
static int slot_of(const uint8_t air[4], int unknown_too) {
    fpvos_held h;
    int i = 1;
    for (; i < SLOTS && g_slot[i].used; i++)
        if (!memcmp(g_slot[i].air, air, 4u)) return i;
    if (i == SLOTS) return 0;
    const int has = fpvos_files_unit(air, &h);
    if (has == 0 && !unknown_too) return 0;
    slot_begin(i, air, &h, has);
    return i;
}

/* ---- the storing thread ---- */

static int next_to_store(void) {
    int at = -1;
    for (int i = 0; i < SLOTS; i++)
        if (g_slot[i].want != g_slot[i].done && (at < 0 || g_slot[i].want < g_slot[at].want)) at = i;
    return at;
}

static void *store_main(void *none) {
    (void)none;
    pthread_mutex_lock(&g_mu);
    for (;;) {
        const int i = next_to_store();
        if (i < 0) {
            (void)pthread_cond_wait(&g_cv, &g_mu);
            continue;
        }
        held_slot *s = &g_slot[i], is = *s;
        s->doing = is.want;
        pthread_mutex_unlock(&g_mu);
        const int ok = fpvos_files_store(i ? is.air : NULL, &is.h, &is.disk) == 0;
        if (!ok) printf("session: %s could not be saved: %s\n", i ? "an air unit's power" : "the bandwidth", strerror(errno));
        pthread_mutex_lock(&g_mu);
        s->disk = is.disk;
        s->done = is.want;
        s->ok = ok;
        s->doing = 0;
        const char c = 1;
        const ssize_t n = write(g_wake[1], &c, 1); /* full: it is awake already */
        (void)n;
    }
    return NULL;
}

static void store_begin(void) {
    pthread_t t;
    sigset_t all, was;
    if (pipe2(g_wake, O_CLOEXEC | O_NONBLOCK) != 0) return;
    (void)sigfillset(&all);
    (void)pthread_sigmask(SIG_SETMASK, &all, &was); /* signals are the main thread's */
    g_storing = pthread_create(&t, NULL, store_main, NULL) == 0;
    (void)pthread_sigmask(SIG_SETMASK, &was, NULL);
    if (g_storing) (void)pthread_detach(t);
}

/* ---- the two words ---- */

static int g_fd_held = -1, g_fd_linked = -1; /* the receiver's: it can only read the first */
static volatile uint64_t *g_held, *g_link;

static void hand_over(void) {
    const held_slot *s = &g_slot[g_cur];
    fpvos_held_word w = { .valid = g_cur != 0, .mhz = g_slot[0].h.value };
    if (g_cur) {
        memcpy(w.air, s->air, 4u);
        w.mw = s->h.value;
        w.kept = slot_kept(g_cur);
    }
    const uint64_t v = fpvos_held_pack(&w);
    if (g_held && __atomic_load_n(g_held, __ATOMIC_RELAXED) != v) __atomic_store_n(g_held, v, __ATOMIC_RELEASE);
}

/* Memory without a file: a file's could not be had any more while the storage is full. -1: there is none */
static int word_make(volatile uint64_t **at, int *fd, int flags) {
    char path[40];
    const int own = (int)syscall(SYS_memfd_create, "fpvos-held", 1u /* MFD_CLOEXEC */);
    if (own < 0) return -1;
    void *m = ftruncate(own, WORD_LEN) == 0 ? mmap(NULL, WORD_LEN, PROT_READ | PROT_WRITE, MAP_SHARED, own, 0) : MAP_FAILED;
    (void)snprintf(path, sizeof path, "/proc/self/fd/%d", own);
    const int child = m != MAP_FAILED ? open(path, flags | O_CLOEXEC) : -1;
    (void)close(own);
    if (child >= 0) {
        *at = m;
        *fd = child;
        return 0;
    }
    if (m != MAP_FAILED) (void)munmap(m, WORD_LEN);
    return -1;
}

const char *fpvos_keep_child(void) {
    static char arg[40];
    if (!g_held || !g_link) return "";
    __atomic_store_n(g_link, 0u, __ATOMIC_RELEASE);
    g_linked = 0;
    (void)snprintf(arg, sizeof arg, "--held=%d,%d", g_fd_held, g_fd_linked);
    return arg;
}

void fpvos_keep_in_child(void) {
    if (g_fd_held >= 0) (void)fcntl(g_fd_held, F_SETFD, 0);
    if (g_fd_linked >= 0) (void)fcntl(g_fd_linked, F_SETFD, 0);
}

int fpvos_keep_open(fpvos_keep_words *w, const char *arg) {
    int a, b;
    char end;
    *w = (fpvos_keep_words){ 0 };
    if (sscanf(arg, "%d,%d%c", &a, &b, &end) != 2 || a < 3 || b < 3) return -1;
    void *held = mmap(NULL, WORD_LEN, PROT_READ, MAP_SHARED, a, 0), *linked = mmap(NULL, WORD_LEN, PROT_READ | PROT_WRITE, MAP_SHARED, b, 0);
    (void)close(a); /* the programs it starts get none */
    (void)close(b);
    if (held == MAP_FAILED || linked == MAP_FAILED) return -1;
    w->held = held;
    w->linked = linked;
    return 0;
}

fpvos_held_word fpvos_keep_held(const fpvos_keep_words *w) { return fpvos_held_unpack(w->held ? __atomic_load_n(w->held, __ATOMIC_ACQUIRE) : 0u); }

void fpvos_keep_linked(const fpvos_keep_words *w, const uint8_t *air) {
    if (w->linked) __atomic_store_n(w->linked, air ? FPVOS_HELD_LINKED | fpvos_held_air(air) : 0u, __ATOMIC_RELEASE);
}

/* Which air unit the receiver has now: its power is handed over */
static void look_linked(void) {
    const uint64_t v = g_link ? __atomic_load_n(g_link, __ATOMIC_ACQUIRE) : 0u;
    g_linked = (v & FPVOS_HELD_LINKED) != 0;
    if (!g_linked) return;
    const uint8_t air[4] = { (uint8_t)(v >> 24), (uint8_t)(v >> 16), (uint8_t)(v >> 8), (uint8_t)v };
    if (g_cur && !memcmp(g_slot[g_cur].air, air, 4u)) return;
    const int i = slot_of(air, 1);
    if (!i) {
        g_linked = 0; /* the word does not fit: the receiver takes the least */
        return;
    }
    g_cur = i;
    hand_over();
    printf("session: another air unit: %d mW\n", g_slot[i].h.value);
}

/* ---- who asks ---- */

enum { SECOND_NONE, SECOND_WAITS, SECOND_SAVED, SECOND_NOT, SECOND_REPLACED };
static const char *const k_second[] = { "", "", "1 saved\n", "1 notsaved\n", "1 replaced\n" };

typedef struct {
    int      fd; /* 0: free */
    int64_t  since;
    unsigned came; /* counts up: many come in one millisecond */
    char     line[FPVOS_ASK_LINE];
    size_t   n;
    int      asker; /* 1 + its place in g_asker: the first answer was given, the second is to come */
    unsigned choice;
} conn;
typedef struct {
    fpvos_ask last; /* its last choice that was a proper request */
    int       slot;
    unsigned  choice; /* 0: it was refused */
    int       second;
    unsigned  used;
} asker;

static conn     g_conn[CONNS];
static asker    g_asker[ASKERS];
static unsigned g_asked;
static int      g_listen = -1;

static int64_t keep_ms(void) {
    struct timespec t;
    return clock_gettime(CLOCK_MONOTONIC, &t) == 0 ? (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000 : 0;
}

static void conn_end(conn *c) {
    (void)close(c->fd);
    memset(c, 0, sizeof *c);
}

static void conn_say(conn *c, const char *text) {
    const ssize_t n = send(c->fd, text, strlen(text), MSG_NOSIGNAL | MSG_DONTWAIT); /* it has read nothing yet: there is room */
    (void)n;
}

/* The asker has closed its side */
static int conn_closed(const conn *c) {
    char b;
    const ssize_t n = recv(c->fd, &b, 1, MSG_PEEK | MSG_DONTWAIT);
    return n == 0 || (n < 0 && errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR);
}

static void say_state(conn *c) {
    char text[FPVOS_ASK_LINE] = "1 ";
    fpvos_state s = { .unit = !g_cur ? FPVOS_UNIT_NONE : g_linked ? FPVOS_UNIT_LINKED : FPVOS_UNIT_LOST, .mhz = g_slot[0].h.value, .mhz_kept = slot_kept(0) };
    if (g_cur) {
        memcpy(s.air, g_slot[g_cur].air, 4u);
        s.mw = g_slot[g_cur].h.value;
        s.mw_kept = slot_kept(g_cur);
    }
    const int n = fpvos_state_text(&s, text + 2, sizeof text - 3u);
    if (n > 0) {
        text[2 + n] = '\n';
        conn_say(c, text);
    }
    conn_end(c);
}

/* Its place, a new one takes that of whoever has not asked for the longest time */
static asker *asker_of(uint32_t id, int slot, int *is_new) {
    asker *at = &g_asker[0];
    *is_new = 0;
    for (int i = 0; i < ASKERS; i++) {
        if (g_asker[i].used && g_asker[i].last.asker == id && g_asker[i].slot == slot) return &g_asker[i];
        if (g_asker[i].used < at->used) at = &g_asker[i];
    }
    for (int i = 0; i < CONNS; i++) /* who still waits there gets no other one's answer */
        if (g_conn[i].fd && g_conn[i].asker == 1 + (int)(at - g_asker)) conn_end(&g_conn[i]);
    memset(at, 0, sizeof *at);
    at->slot = slot;
    *is_new = 1;
    return at;
}

/* Why not, or NULL: it is taken */
static const char *refused(const conn *c, const fpvos_ask *a, int slot) {
    const int is_width = a->what == FPVOS_ASK_WIDTH, counts = g_slot[slot].h.value, higher = a->wanted > counts;
    if (higher && !is_width && slot != g_cur) return g_cur ? "other" : "none";
    if (higher && a->shown != counts) return "changed";
    return (higher || is_width) && conn_closed(c) ? "" : NULL;
}

static void take(conn *c, asker *who, const fpvos_ask *a, int slot) {
    held_slot *s = &g_slot[slot];
    pthread_mutex_lock(&g_mu);
    s->h.value = a->wanted;
    s->want = ++g_choice;
    if (!g_storing) s->done = s->want, s->ok = 0;
    pthread_mutex_unlock(&g_mu);
    hand_over(); /* before anything else */
    pthread_mutex_lock(&g_mu);
    (void)pthread_cond_signal(&g_cv);
    pthread_mutex_unlock(&g_mu);
    who->choice = g_choice;
    who->second = SECOND_WAITS;
    c->choice = g_choice;
}

static void serve(conn *c) {
    fpvos_ask a;
    int is_new;
    if (!fpvos_ask_read(c->line, c->n, &a)) {
        conn_say(c, "1 refused form\n");
        conn_end(c);
        return;
    }
    if (a.what == FPVOS_ASK_GET) {
        say_state(c);
        return;
    }
    const int slot = a.what == FPVOS_ASK_WIDTH ? 0 : slot_of(a.air, 0);
    if (a.what == FPVOS_ASK_POWER && !slot) { /* decision B: nobody chooses for an air unit that was never seen */
        conn_say(c, g_cur ? "1 refused other\n" : "1 refused none\n");
        conn_end(c);
        return;
    }
    asker *who = asker_of(a.asker, slot, &is_new);
    const int again = !is_new && a.number == who->last.number, same = again && !memcmp(&a, &who->last, sizeof a);
    const char *why = !is_new && (a.number < who->last.number || (again && !same)) ? "old" : NULL;
    who->used = ++g_asked;
    if (!why) {
        who->last = a;
        if (!same || !who->choice) {
            who->choice = 0;
            who->second = SECOND_NONE;
            why = refused(c, &a, slot);
            if (!why) take(c, who, &a, slot);
        }
    }
    if (why) {
        char text[32];
        (void)snprintf(text, sizeof text, "1 refused %s\n", why);
        if (*why) conn_say(c, text);
        conn_end(c);
        return;
    }
    c->choice = who->choice;
    c->asker = 1 + (int)(who - g_asker);
    conn_say(c, "1 taken\n");
}

/* The second answers that are known by now */
static void settle(void) {
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < ASKERS; i++) {
        asker *a = &g_asker[i];
        if (a->second != SECOND_WAITS) continue;
        const held_slot *s = &g_slot[a->slot];
        if (a->choice == s->done) a->second = s->ok ? SECOND_SAVED : SECOND_NOT;
        else if (a->choice != s->want && a->choice != s->doing) a->second = SECOND_REPLACED;
    }
    pthread_mutex_unlock(&g_mu);
    for (int i = 0; i < CONNS; i++) {
        conn *c = &g_conn[i];
        if (!c->fd || !c->asker) continue;
        const asker *a = &g_asker[c->asker - 1];
        if (a->choice == c->choice && a->second == SECOND_WAITS) continue;
        conn_say(c, a->choice == c->choice ? k_second[a->second] : k_second[SECOND_REPLACED]);
        conn_end(c);
    }
}

/* A place for one more: that of the oldest which only waits for its second answer, so that slow storage keeps nobody from asking for less */
static conn *conn_free(void) {
    conn *at = NULL;
    for (int i = 0; i < CONNS; i++) {
        if (!g_conn[i].fd) return &g_conn[i];
        if (g_conn[i].asker && (!at || g_conn[i].came < at->came)) at = &g_conn[i];
    }
    if (at) conn_end(at);
    return at;
}

static void accept_one(void) {
    const int fd = accept4(g_listen, NULL, NULL, SOCK_CLOEXEC | SOCK_NONBLOCK);
    if (fd < 0) return;
    struct ucred who;
    socklen_t len = sizeof who;
    const int ours = getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &who, &len) == 0 && (who.uid == 0 || who.uid == geteuid());
    conn *c = ours ? conn_free() : NULL;
    if (!c) {
        (void)close(fd);
        return;
    }
    static unsigned count;
    *c = (conn){ .fd = fd, .since = keep_ms(), .came = ++count };
}

static void conn_read(conn *c) {
    if (c->asker) { /* it owes nothing more: it has gone, or sends a second request, which has no place here */
        conn_end(c);
        return;
    }
    const ssize_t n = recv(c->fd, c->line + c->n, sizeof c->line - 1 - c->n, MSG_DONTWAIT);
    if (n < 0 && (errno == EAGAIN || errno == EINTR)) return;
    if (n > 0) c->n += (size_t)n;
    c->line[c->n] = 0;
    if (memchr(c->line, '\n', c->n) || c->n == sizeof c->line - 1) serve(c);
    else if (n <= 0) conn_end(c);
}

static void listen_begin(void) {
    struct sockaddr_un at = { .sun_family = AF_UNIX };
    if (fpvos_run_file(at.sun_path, sizeof at.sun_path, FPVOS_ASK_FILE) != 0) {
        printf("session: nobody can choose power and bandwidth: the socket's path is too long\n");
        return;
    }
    const int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    (void)unlink(at.sun_path);
    if (fd >= 0 && bind(fd, (struct sockaddr *)&at, sizeof at) == 0 && chmod(at.sun_path, 0600) == 0 && listen(fd, CONNS) == 0) {
        g_listen = fd;
        return;
    }
    printf("session: nobody can choose power and bandwidth: no socket: %s\n", strerror(errno));
    if (fd >= 0) (void)close(fd);
}

/* ---- the session's side ---- */

void fpvos_keep_begin(void) {
    fpvos_held w;
    (void)fpvos_files_begin();
    const int has = fpvos_files_width(&w);
    slot_begin(0, NULL, &w, has);
    if (word_make(&g_held, &g_fd_held, O_RDONLY) != 0 || word_make(&g_link, &g_fd_linked, O_RDWR) != 0)
        printf("session: no memory to hand power and bandwidth to the receiver: %s\n", strerror(errno));
    hand_over();
    store_begin();
    listen_begin();
}

void fpvos_keep_turn(int ms) {
    const int64_t until = keep_ms() + ms;
    for (;;) {
        struct pollfd p[CONNS + 2];
        int at[CONNS + 2], n = 0;
        look_linked();
        settle();
        hand_over(); /* saved, or not */
        const int64_t left = until - keep_ms();
        if (left <= 0) return;
        if (g_listen >= 0) p[n] = (struct pollfd){ .fd = g_listen, .events = POLLIN }, at[n++] = -1;
        if (g_wake[0] >= 0) p[n] = (struct pollfd){ .fd = g_wake[0], .events = POLLIN }, at[n++] = -2;
        for (int i = 0; i < CONNS; i++)
            if (g_conn[i].fd) p[n] = (struct pollfd){ .fd = g_conn[i].fd, .events = POLLIN }, at[n++] = i;
        const int r = poll(p, (nfds_t)n, (int)left);
        if (r < 0) return; /* a signal: the session wants to know */
        for (int i = 0; i < n; i++) {
            char b[32];
            if (!p[i].revents) continue;
            if (at[i] == -1) accept_one();
            else if (at[i] == -2) while (read(g_wake[0], b, sizeof b) > 0) {}
            else if (g_conn[at[i]].fd == p[i].fd) conn_read(&g_conn[at[i]]);
        }
        for (int i = 0; i < CONNS; i++)
            if (g_conn[i].fd && !g_conn[i].asker && keep_ms() - g_conn[i].since > READ_MS) conn_end(&g_conn[i]);
    }
}

void fpvos_keep_end(int ms) {
    const int64_t until = keep_ms() + ms;
    for (;;) {
        pthread_mutex_lock(&g_mu);
        const int open = g_storing && next_to_store() >= 0;
        pthread_mutex_unlock(&g_mu);
        if (!open || keep_ms() >= until) break;
        fpvos_keep_turn(20);
    }
    settle();
    struct sockaddr_un at;
    if (g_listen < 0) return;
    if (fpvos_run_file(at.sun_path, sizeof at.sun_path, FPVOS_ASK_FILE) == 0) (void)unlink(at.sun_path);
    (void)close(g_listen);
    g_listen = -1;
}
