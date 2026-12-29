/*
 * dji_id.h: which aircraft is on DJI's own link, without saying its serial number.
 *
 * DJI's UI asks a linked aircraft for its serial number by itself, some seconds after linking (PAIRED.md). We read the copy it
 * keeps. The number is private: it stays in this process. What is written is a hash of it with a secret of these goggles, so
 * a number that somebody guesses cannot be compared with it either, unless they have the secret too.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_DJI_ID_H
#define HOME_DJI_ID_H

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#define DJI_SN_CAP    32        /* DJI's own buffer has this size */
#define DJI_SN_LEAST  8
#define DJI_ID_CAP    18        /* "d" and 16 hex digits */
#define DJI_KEY_BYTES 16
#define DJI_STALE_LOOKS 8       /* 2 s without a link: a number that is still there is the last aircraft's */

/* ---- is it a serial number, and this aircraft's? ---- */

typedef struct {
    char was[DJI_SN_CAP];       /* at the last look; "": none */
    char stale[DJI_SN_CAP];     /* it was there without a link: an answer that came too late, of an aircraft that has gone */
    int unlinked, known;        /* looks without a link; `was` can be believed */
} dji_sn;

/* Letters and digits, not all the same one (an empty flash reads as 000 or FFF) */
static inline int dji_sn_ok(const char *s) {
    size_t n = 0;
    int differ = 0;
    for (; n < DJI_SN_CAP && s[n]; n++) {
        const char c = s[n];
        if (!((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z'))) return 0;
        differ |= c != s[0];
    }
    return n >= DJI_SN_LEAST && n < DJI_SN_CAP && differ;
}

/* Every look. linked: 1, 0, or -1 when DJI's UI cannot be asked. now: DJI's text, "" when it says that it has none. The same
 * at two looks in a row, as DJI may be writing it at this moment. */
static inline dji_sn dji_sn_step(dji_sn t, int linked, const char *now) {
    char s[DJI_SN_CAP] = "";
    if (dji_sn_ok(now)) snprintf(s, sizeof s, "%s", now);
    if (linked != 1) {
        t.known = 0;
        t.was[0] = 0;
        if (linked < 0) return t;
        if (t.unlinked < DJI_STALE_LOOKS) t.unlinked++;
        if (!s[0]) t.stale[0] = 0;
        else if (t.unlinked >= DJI_STALE_LOOKS) memcpy(t.stale, s, sizeof s);
        return t;
    }
    t.unlinked = 0;
    if (strcmp(s, t.stale)) t.stale[0] = 0;
    t.known = s[0] && !t.stale[0] && !strcmp(s, t.was);
    memcpy(t.was, s, sizeof s);
    return t;
}

/* ---- the hash: SipHash-2-4 ---- */

static inline uint64_t dji_le64(const uint8_t *p) {
    uint64_t v = 0;
    for (int i = 7; i >= 0; i--) v = v << 8 | p[i];
    return v;
}

static inline void dji_sip_rounds(uint64_t v[4], int n) {
#define DJI_ROTL(x, b) ((x) << (b) | (x) >> (64 - (b)))
    while (n--) {
        v[0] += v[1]; v[1] = DJI_ROTL(v[1], 13) ^ v[0]; v[0] = DJI_ROTL(v[0], 32);
        v[2] += v[3]; v[3] = DJI_ROTL(v[3], 16) ^ v[2];
        v[0] += v[3]; v[3] = DJI_ROTL(v[3], 21) ^ v[0];
        v[2] += v[1]; v[1] = DJI_ROTL(v[1], 17) ^ v[2]; v[2] = DJI_ROTL(v[2], 32);
    }
#undef DJI_ROTL
}

static inline uint64_t dji_sip(const uint8_t key[DJI_KEY_BYTES], const void *data, size_t n) {
    const uint8_t *p = data;
    const uint64_t k0 = dji_le64(key), k1 = dji_le64(key + 8);
    uint64_t v[4] = { k0 ^ 0x736f6d6570736575u, k1 ^ 0x646f72616e646f6du, k0 ^ 0x6c7967656e657261u, k1 ^ 0x7465646279746573u };
    uint8_t last[8] = { 0 };
    size_t at = 0;
    for (; at + 8 <= n; at += 8) {
        const uint64_t m = dji_le64(p + at);
        v[3] ^= m; dji_sip_rounds(v, 2); v[0] ^= m;
    }
    memcpy(last, p + at, n - at);
    last[7] = (uint8_t)n;
    const uint64_t m = dji_le64(last);
    v[3] ^= m; dji_sip_rounds(v, 2); v[0] ^= m;
    v[2] ^= 0xff;
    dji_sip_rounds(v, 4);
    return v[0] ^ v[1] ^ v[2] ^ v[3];
}

static inline void dji_id_of(const uint8_t key[DJI_KEY_BYTES], const char *sn, char out[DJI_ID_CAP]) {
    snprintf(out, DJI_ID_CAP, "d%016llx", (unsigned long long)dji_sip(key, sn, strlen(sn)));
}

/* ---- the secret: made once, kept next to the list of aircraft that it belongs to ---- */

static inline int dji_bytes_read(const char *path, uint8_t *out, size_t n) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    const ssize_t got = read(fd, out, n);
    close(fd);
    return got == (ssize_t)n ? 0 : (errno = EIO, -1);
}

/* 0, or -1: then nobody is recognised, as an id that is another one after a restart would be worse than none */
static inline int dji_key_load(const char *path, uint8_t key[DJI_KEY_BYTES]) {
    char tmp[300];
    if (dji_bytes_read(path, key, DJI_KEY_BYTES) == 0) return 0;
    if (errno != ENOENT && errno != EIO) return -1;             /* it may be there and good. EIO: cut short, of no use */
    if (snprintf(tmp, sizeof tmp, "%s.tmp", path) >= (int)sizeof tmp || dji_bytes_read("/dev/urandom", key, DJI_KEY_BYTES) != 0) return -1;
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return -1;
    const int whole = write(fd, key, DJI_KEY_BYTES) == DJI_KEY_BYTES && fsync(fd) == 0;
    if (close(fd) == 0 && whole && rename(tmp, path) == 0) return 0;
    (void)unlink(tmp);
    return -1;
}

/* ---- run/radio/seen.dji (ui/seen.h). id "": nobody is there, or nobody knows yet who ---- */

static inline void dji_seen_say(char *out, size_t cap, const char *boot, const char *id) {
    char who[80] = "";
    if (id[0]) snprintf(who, sizeof who, "seen id=%s channel=- mhz=0 dbm=- age_ms=0 state=busy name=\n", id);
    snprintf(out, cap, "boot=%s seq=0 source=none\n%send=%s listened_ms=0\n", boot, who, id[0] ? "ok" : "nothing");
}

#endif
