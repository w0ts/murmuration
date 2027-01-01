/*
 * fpvos_region.h: what the region of the goggles allows an air unit: how much power, and between which frequencies.
 *
 * The goggles' own replies have DJI's table for that (fpvos_tx_pwr.h), which the radio core enforces. The air unit knows no region: it sends
 * as strong and as wide as we ask it to. So what the settings say goes through here first.
 *
 *   US, CA, PR   1 W into the antenna, up to 6 dBi: 5725 to 5850 MHz. 47 CFR 15.247(b)(3), (b)(4); 15.407(a)(3)(i). RSS-247 issue 4.
 *                From 5850 on only indoors or beside an indoor access point: 15.407(a)(3)(ii) and on
 *   EU, EFTA, GB 25 mW e.i.r.p., 5725 to 5875 MHz: non-specific short range devices, ERC/DEC/(01)06, Decision 2006/771/EC, EN 300 440
 *   all others, and when it is not known: the lower of both, 25 mW and 5725 to 5850 MHz
 *
 * The region is the country in DJI's calibration file, as for our own transmitter, or the one that the pilot chose in Home and answered for
 * (fpvos_region_hand()): that one counts for the air unit only, never for our own transmitter. Nothing else says it: the language of the goggles' Android
 * ("persist.sys.country") is no place.
 *
 * An air unit's lowest level is 13 dBm (20 mW) into its antenna. With 2 dBi that is 15 dBm e.i.r.p., 1 dB over the 25 mW: less it cannot.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_REGION_H
#define FPVOS_REGION_H

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_air.h"

typedef struct {
    int mw;       /* the air unit's highest level may be this one */
    int from, to; /* MHz */
} fpvos_region;

/* rust/home/src/region.rs has the first list too, its test compares them */
#define FPVOS_REGION_1W "US CA PR"
#define FPVOS_REGION_EU "AT BE BG HR CY CZ DK EE FI FR DE GR HU IE IT LV LT LU MT NL PL PT RO SK SI ES SE IS LI NO CH GB"

static inline int fpvos_region_in(const char *list, const char *cc) {
    if (!cc || !cc[0] || !cc[1] || cc[2]) return 0;
    for (; ; list += 3) {
        if (list[0] == (cc[0] & ~0x20) && list[1] == (cc[1] & ~0x20)) return 1;
        if (!list[2]) return 0;
    }
}

static inline fpvos_region fpvos_region_of(const char *cc) {
    if (fpvos_region_in(FPVOS_REGION_1W, cc)) return (fpvos_region){ 1000, 5725, 5850 };
    if (fpvos_region_in(FPVOS_REGION_EU, cc)) return (fpvos_region){ 25, 5725, 5875 };
    return (fpvos_region){ 25, 5725, 5850 };
}

/* The country in DJI's cp_nvram.bin, 0; -1 and "": there is none */
static inline int fpvos_region_read(const char *path, char cc[4]) {
    char head[4], at[2];
    memset(cc, 0, 4u);
    const int f = open(path, O_RDONLY | O_CLOEXEC);
    if (f < 0) return -1;
    const int ok = pread(f, head, 4u, 0) == 4 && !memcmp(head, "SDRH", 4u) && pread(f, at, 2u, 0x52) == 2;
    (void)close(f);
    if (!ok) return -1;
    for (int i = 0; i < 2; i++) if ((at[i] & ~0x20) < 'A' || (at[i] & ~0x20) > 'Z') return -1;
    memcpy(cc, at, 2u);
    return 0;
}

/* ---- Chosen by hand ----
 * In the data directory, written by Home alone (rust/home/src/region.rs) after its warning was confirmed: the name, then the file's own number and
 * the second it was written in. A file that was brought back from a copy has another number or was changed later: it does not count, and the
 * warning comes again. Then, and for one that is damaged or cannot be read, the lowest limits count, since DJI's may be looser than what was chosen.
 * Without a file DJI's counts, as delivered */
#define FPVOS_REGION_FILE "region"
#define FPVOS_REGION_SLACK_S 10

typedef struct { const char *name, *cc; } fpvos_region_name; /* the country that has its limits */
static const fpvos_region_name k_fpvos_region_hand[] = { { "Europe", "DE" }, { "USA and Canada", "US" }, { "Other", "--" } };
static const fpvos_region_name k_fpvos_region_bad = { "region file invalid", "--" };

/* NULL: there is none, DJI's file counts */
static inline const fpvos_region_name *fpvos_region_hand(const char *path) {
    char text[96];
    struct stat st;
    long long number = 0, at = 0;
    const int f = open(path, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
    if (f < 0) return errno == ENOENT ? NULL : &k_fpvos_region_bad;
    const ssize_t n = fstat(f, &st) == 0 && S_ISREG(st.st_mode) ? read(f, text, sizeof text - 1u) : -1;
    (void)close(f);
    if (n <= 0) return &k_fpvos_region_bad;
    text[n] = 0;
    char *own = strchr(text, '\n');
    if (!own) return &k_fpvos_region_bad;
    *own++ = 0;
    if (sscanf(own, "%lld %lld", &number, &at) != 2 || number != (long long)st.st_ino) return &k_fpvos_region_bad;
    const long long later = (long long)st.st_ctime - at;
    if (later < -1 || later > FPVOS_REGION_SLACK_S) return &k_fpvos_region_bad;
    for (size_t i = 0; i < sizeof k_fpvos_region_hand / sizeof k_fpvos_region_hand[0]; i++)
        if (!strcmp(text, k_fpvos_region_hand[i].name)) return &k_fpvos_region_hand[i];
    return &k_fpvos_region_bad;
}

/* What counts for the air unit: `cc` is DJI's, `path` that file */
static inline fpvos_region fpvos_region_here(const char *cc, const char *path) {
    const fpvos_region_name *hand = fpvos_region_hand(path);
    return fpvos_region_of(hand ? hand->cc : cc);
}

/* The air unit's power that was chosen (fpvos_air.h), or the highest level below it that the region allows. What is no level: the lowest */
static inline int fpvos_region_power(int power, const fpvos_region *r) {
    int i = fpvos_air_level(power);
    if (i <= 0) return FPVOS_AIR_LEAST_MW;
    const int up_to = power != k_fpvos_air[i].mw;
    while (i > 0 && k_fpvos_air[i].mw > r->mw) i--;
    return i ? k_fpvos_air[i].mw + up_to : FPVOS_AIR_LEAST_MW;
}

/* That limit in dBm, for the bench's fixed level */
static inline int fpvos_region_dbm(const fpvos_region *r) { return k_fpvos_air[fpvos_air_level(fpvos_region_power(4000, r))].dbm; }

/* The list for the air unit's power, cut off there. Returns how many are left */
static inline int fpvos_region_offer(const fpvos_air_choice *k, int n, const fpvos_region *r) {
    while (n > 1 && k[n - 1].mw > r->mw) n--;
    return n;
}

/* The widest signal up to `most` MHz that stays between the region's ends around `mhz`. By its name: 40 MHz have tones over 37.8, 20 over 18.9.
 * Never less than 5, with which every link begins */
static inline int fpvos_region_width(int most, int mhz, const fpvos_region *r) {
    while (most > 5 && (2 * mhz - most < 2 * r->from || 2 * mhz + most > 2 * r->to)) most /= 2;
    return most;
}

/* Whether even the narrowest signal, 5 MHz, stays between the ends there: else nothing is sent on it */
static inline int fpvos_region_has(int mhz, const fpvos_region *r) { return 2 * mhz - 5 >= 2 * r->from && 2 * mhz + 5 <= 2 * r->to; }

/* An air unit that reports `power` as set: the mW of its level if the region does not allow that, else 0. What is no level here is taken as it is
 * said, and may be one more: "up to" */
static inline int fpvos_region_over(int power, const fpvos_region *r) {
    const int row = fpvos_air_level(power);
    if (row < 0) return power > r->mw + 1 ? power : 0;
    return k_fpvos_air[row].mw > r->mw ? k_fpvos_air[row].mw : 0;
}

#endif /* FPVOS_REGION_H */
