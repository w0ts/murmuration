/*
 * tg_popvideo.h — a popup's frames (tg_popup.h) in the goggles' video memory instead of a file in RAM: 7.9 MB of the ordinary memory
 * for a page over the whole screen, while it is open.
 *
 * Off unless config/popup_video exists. Not seen on the goggles yet.
 *
 *   - The app has the frames, header and pixels, in cached video memory that its processor and core.display's both map. The popup
 *     file stays, as long as ever but almost empty: a header with TG_POPUP_MAGIC_VIDEO, which a reader that does not know this
 *     refuses, and the sign of life (tg_life.h) at its usual place. Only their pages take memory.
 *   - Video memory has no name, so the app hands it over: a datagram to core.display's socket with the file descriptor, and which
 *     popup file it belongs to. A program that the app starts gets the descriptor with it (TG_POPVIDEO_ENV).
 *   - Whatever goes wrong (too little video memory, no descriptor, not handed over, not shown in time), the app
 *     makes the file in RAM as before and draws its frame into that. It marks the frames it leaves with magic 0.
 *   - The kernel keeps the memory until the last of the two has unmapped it, so nobody's mapping loses its pages when the other
 *     one ends or crashes.
 *
 * Header-only so a host test can drive both sides. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_POPVIDEO_H
#define TG_POPVIDEO_H

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

#include "tg_popup.h"

#define TG_POPVIDEO_SWITCH "popup_video"        /* below TG_PATH_CONFIG */
#define TG_POPVIDEO_ENV "TG_POPUP_VIDEO"
#define TG_POPVIDEO_LOOK_MS 250
#define TG_POPVIDEO_ANSWER_MS 3000              /* from the first frame on; as long as an app waits for any popup to be shown */
#define TG_POPVIDEO_AGAIN_MS 15000              /* one that was shown: the UI may be starting anew */

typedef struct __attribute__((packed)) { char what; uint64_t dev, ino; } tg_popvideo_word;     /* what: 'v' */

/* core.display's side: what came last, until the popup is closed */
typedef struct { int fd; uint64_t dev, ino; } tg_popvideo;

static inline void tg_popvideo_drop(tg_popvideo *v) {
    if (v->fd >= 0) close(v->fd);
    v->fd = -1;
}

/* What was handed over for another file than the one that is there now is kept for nobody: the app has gone over to a file in RAM */
static inline void tg_popvideo_tidy(tg_popvideo *v, const char *file) {
    struct stat st;
    if (v->fd >= 0 && (stat(file, &st) < 0 || (uint64_t)st.st_dev != v->dev || (uint64_t)st.st_ino != v->ino)) tg_popvideo_drop(v);
}

/* 1: sent. `file`: of the popup file */
static inline int tg_popvideo_send(int sock, const struct sockaddr_un *to, int fd, const struct stat *file) {
    tg_popvideo_word w = { 'v', (uint64_t)file->st_dev, (uint64_t)file->st_ino };
    union { struct cmsghdr h; char b[CMSG_SPACE(sizeof(int))]; } c;
    memset(&c, 0, sizeof c);
    struct iovec io = { &w, sizeof w };
    struct msghdr m = { .msg_name = (void *)to, .msg_namelen = sizeof *to, .msg_iov = &io, .msg_iovlen = 1,
                        .msg_control = c.b, .msg_controllen = sizeof c.b };
    struct cmsghdr *h = CMSG_FIRSTHDR(&m);
    h->cmsg_level = SOL_SOCKET;
    h->cmsg_type = SCM_RIGHTS;
    h->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(h), &fd, sizeof fd);
    return sendmsg(sock, &m, 0) == (ssize_t)sizeof w;
}

/* As recv. What is handed over with a 'v' goes into `v`, in place of what was there; anything else that came along is closed */
static inline ssize_t tg_popvideo_recv(int sock, char *b, size_t size, tg_popvideo *v) {
    union { struct cmsghdr h; char b[CMSG_SPACE(4 * sizeof(int))]; } c;
    struct iovec io = { b, size };
    struct msghdr m = { .msg_iov = &io, .msg_iovlen = 1, .msg_control = c.b, .msg_controllen = sizeof c.b };
#ifdef MSG_CMSG_CLOEXEC
    const ssize_t n = recvmsg(sock, &m, MSG_CMSG_CLOEXEC);
#else
    const ssize_t n = recvmsg(sock, &m, 0);     /* macOS, host tests only */
#endif
    if (n < 0) return n;
    tg_popvideo_word w = { 0, 0, 0 };
    if (n == (ssize_t)sizeof w) memcpy(&w, b, sizeof w);
    for (struct cmsghdr *h = CMSG_FIRSTHDR(&m); h; h = CMSG_NXTHDR(&m, h)) {
        if (h->cmsg_level != SOL_SOCKET || h->cmsg_type != SCM_RIGHTS) continue;
        for (size_t at = 0; CMSG_LEN(at + sizeof(int)) <= h->cmsg_len; at += sizeof(int)) {
            int fd;
            memcpy(&fd, CMSG_DATA(h) + at, sizeof fd);
            if (v && w.what == 'v') {
                tg_popvideo_drop(v);
                *v = (tg_popvideo){ fd, w.dev, w.ino };
                (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
            } else close(fd);
        }
    }
    return n;
}

/* The frames that belong to a popup file with this header, read-only. NULL: they are not in there. A mapping that is longer than the
 * memory would end the program that reads it, so its size is asked for first */
static inline tg_popup_hdr *tg_popvideo_map(int fd, const tg_popup_hdr *file, size_t *len) {
    if (fd < 0 || file->magic != TG_POPUP_MAGIC_VIDEO || file->w <= 0 || file->h <= 0 || file->w > 8192 || file->h > 8192) return NULL;
    *len = tg_popup_life_at(file->w, file->h);
    if (lseek(fd, 0, SEEK_END) < (off_t)*len) return NULL;
    void *m = mmap(NULL, *len, PROT_READ, MAP_SHARED, fd, 0);
    if (m == MAP_FAILED) return NULL;
    const tg_popup_hdr *h = m;
    if (h->magic == TG_POPUP_MAGIC && h->x == file->x && h->y == file->y && h->w == file->w && h->h == file->h) return m;
    munmap(m, *len);
    return NULL;
}

#endif /* TG_POPVIDEO_H */
