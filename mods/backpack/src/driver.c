// SPDX-License-Identifier: AGPL-3.0-or-later
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "driver.h"

static int fail(char *err, size_t n, const char *what, const char *path) {
    snprintf(err, n, "%s %s: %s", what, path, errno ? strerror(errno) : "not the expected file");
    return -1;
}

static uint32_t word(const uint8_t *p) { return p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }

/* The file is 12.4 MB and the goggles have some 60 MB free: it goes through in pieces, never whole in memory */
#define PIECE 65536

/* 1: each word is there as it was */
static int as_it_was(int fd, const driver_word_t *w, size_t count) {
    uint8_t is[4];
    for (size_t i = 0; i < count; i++)
        if (pread(fd, is, sizeof is, (off_t)w[i].offset) != (ssize_t)sizeof is || word(is) != w[i].was) return 0;
    return 1;
}

/* The bytes of the words that lie in this piece, which begins at from: a word may lie in two.
 * 0: one is not as it was any more */
static int change(uint8_t *piece, size_t from, size_t k, const driver_word_t *w, size_t count) {
    for (size_t i = 0; i < count; i++)
        for (size_t b = 0; b < 4; b++) {
            const size_t at = w[i].offset + b;
            if (at < from || at - from >= k) continue;
            if (piece[at - from] != (uint8_t)(w[i].was >> (8 * b))) return 0;
            piece[at - from] = (uint8_t)(w[i].now >> (8 * b));
        }
    return 1;
}

static int write_all(int out, const uint8_t *data, size_t k) {
    for (size_t put = 0; put < k; ) {
        const ssize_t n = write(out, data + put, k - put);
        if (n <= 0) return -1;
        put += (size_t)n;
    }
    return 0;
}

/* fd: written from where it is, then rewound */
int driver_patch_fd(const char *src, int out, size_t size, const driver_word_t *w, size_t count, char *err, size_t n) {
    static uint8_t piece[PIECE];
    errno = 0;
    for (size_t i = 0; i < count; i++) if (w[i].offset + 4 > size) return fail(err, n, "cannot patch", src);
    const int fd = open(src, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return fail(err, n, "cannot read", src);
    struct stat st;
    if (fstat(fd, &st) || (size_t)st.st_size != size || !as_it_was(fd, w, count)) {
        close(fd);
        errno = 0;
        return fail(err, n, "another firmware's", src);
    }
    size_t got = 0;
    ssize_t k;
    int same = 1, written = 1;
    while (written && got < size && (k = read(fd, piece, sizeof piece)) > 0) {
        same = change(piece, got, (size_t)k, w, count);
        if (!same) break;
        written = !write_all(out, piece, (size_t)k);
        got += (size_t)k;
    }
    close(fd);
    if (!same || (written && got != size)) return fail(err, n, "cannot read", src);
    if (!written || lseek(out, 0, SEEK_SET) != 0) return fail(err, n, "cannot write", "the copy");
    return 0;
}

int driver_patch(const char *src, const char *dst, size_t size, const driver_word_t *w, size_t count, char *err, size_t n) {
    unlink(dst);
    const int fd = open(dst, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return fail(err, n, "cannot write", dst);
    int rc = driver_patch_fd(src, fd, size, w, count, err, n);
    if (close(fd) && !rc) rc = fail(err, n, "cannot write", dst);
    if (rc) unlink(dst);
    return rc;
}
