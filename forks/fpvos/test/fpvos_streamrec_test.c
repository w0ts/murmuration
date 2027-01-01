/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* The camera stream recorder. With a file argument (an H.265 Annex B stream) and a directory it records that stream
 * there, to be looked at with ffprobe. */
#include "../service/fpvos_streamrec.c"
#include <sys/wait.h>

static int failed, checks;
#define CHECK(x) do { checks++; if (!(x)) { failed++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

typedef struct { uint8_t p[96]; size_t bit; } writer_bits;
static void wr(writer_bits *w, unsigned n, uint32_t v)
{
    while (n--) {
        if (v >> n & 1u) w->p[w->bit / 8u] |= (uint8_t)(0x80u >> w->bit % 8u);
        w->bit++;
    }
}
static void wr_ue(writer_bits *w, uint32_t v)
{
    unsigned n = 0;
    while ((v + 1u) >> (n + 1u)) n++;
    wr(w, n, 0), wr(w, n + 1u, v + 1u);
}

/* A keyframe (VPS, SPS, PPS, slice) or a slice alone */
static size_t make_au(uint8_t *out, int key, int width, int height, int mark)
{
    size_t n = 0;
#define NAL(type) do { memcpy(out + n, "\0\0\0\1", 4), n += 4; out[n++] = (uint8_t)((type) << 1); out[n++] = 1; } while (0)
    if (key) {
        NAL(32); out[n++] = 0x0c, out[n++] = 0x11;
        writer_bits w = { { 0 }, 0 };
        wr(&w, 8, 0x01);                        /* vps 0, one layer, nested */
        wr(&w, 8, 0x01), wr(&w, 32, 0x60000000), wr(&w, 32, 0x90000000), wr(&w, 16, 0x1111), wr(&w, 8, 123);
        wr_ue(&w, 0), wr_ue(&w, 1), wr_ue(&w, (uint32_t)width), wr_ue(&w, (uint32_t)height + 8u);
        wr(&w, 1, 1), wr_ue(&w, 0), wr_ue(&w, 0), wr_ue(&w, 0), wr_ue(&w, 4);
        wr_ue(&w, 0), wr_ue(&w, 0), wr(&w, 8, 0x80);
        NAL(33);
        int zeros = 0;
        for (size_t i = 0; i < (w.bit + 7u) / 8u; i++) { /* with emulation prevention */
            if (zeros >= 2 && w.p[i] <= 3) out[n++] = 3, zeros = 0;
            zeros = w.p[i] ? 0 : zeros + 1;
            out[n++] = w.p[i];
        }
        NAL(34); out[n++] = 0xc1, out[n++] = 0x73;
    }
    NAL(key ? 19 : 1);
    out[n++] = 0x80, out[n++] = (uint8_t)mark, out[n++] = 0x55;
    return n;
}

static uint32_t be32(const uint8_t *p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }

static uint8_t *slurp(const char *path, size_t *len)
{
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    *len = (size_t)ftell(f);
    rewind(f);
    uint8_t *p = malloc(*len ? *len : 1);
    if (p && fread(p, 1, *len, f) != *len) free(p), p = NULL;
    fclose(f);
    return p;
}

/* The top boxes as one string; 0 if they do not add up */
static int tops(const uint8_t *p, size_t len, char *out, size_t cap)
{
    size_t at = 0, o = 0;
    out[0] = 0;
    while (at + 8 <= len) {
        uint64_t size = be32(p + at);
        if (size == 1) size = (uint64_t)be32(p + at + 8) << 32 | be32(p + at + 12);
        if (size < 8 || at + size > len) return 0;
        o += (size_t)snprintf(out + o, cap - o, "%.4s ", p + at + 4);
        at += size;
    }
    return at == len;
}

static const uint8_t *find(const uint8_t *p, size_t len, const char *type)
{
    for (size_t i = len; i-- > 0;)
        if (i + 4 <= len && !memcmp(p + i, type, 4)) return p + i + 4;
    return NULL;
}

static const uint8_t *first(const uint8_t *p, size_t len, const char *type)
{
    for (size_t i = 0; i + 4 <= len; i++)
        if (!memcmp(p + i, type, 4)) return p + i + 4;
    return NULL;
}

/* In the index at the end: the empty one the file began with is still inside the mdat */
static const uint8_t *indexed(const uint8_t *p, size_t len, const char *type)
{
    const uint8_t *moov = find(p, len, "moov");
    return moov ? first(moov, len - (size_t)(moov - p), type) : NULL;
}

/* The telemetry track's samples, as text */
typedef struct { uint64_t at; char s[70000]; size_t n; } msample;
static msample samples[8];

static void keep(msample *m, uint64_t at, const uint8_t *p, size_t n)
{
    m->at = at, m->n = n;
    if (n >= sizeof m->s) n = sizeof m->s - 1;
    memcpy(m->s, p, n);
    m->s[n] = 0;
}

/* of a closed file, by its index: its track is the last one */
static int meta_index(const uint8_t *p, size_t len)
{
    const uint8_t *stsz = find(p, len, "stsz"), *stsc = find(p, len, "stsc"), *co64 = find(p, len, "co64"), *stts = find(p, len, "stts");
    if (!stsz || !stsc || !co64 || !stts) return 0;
    const uint32_t n = be32(stsz + 8), nc = be32(co64 + 4), ne = be32(stsc + 4);
    uint32_t at_sample = 0, run = 0, left = n ? be32(stts + 8) : 0;
    uint64_t t = 0;
    for (uint32_t c = 0, e = 0; c < nc && at_sample < n && at_sample < 8; c++) {
        while (e + 1 < ne && be32(stsc + 8 + 12 * (e + 1)) <= c + 1) e++;
        uint64_t off = (uint64_t)be32(co64 + 8 + 8 * c) << 32 | be32(co64 + 12 + 8 * c);
        for (uint32_t k = be32(stsc + 12 + 12 * e); k && at_sample < n && at_sample < 8; k--, at_sample++) {
            const uint32_t size = be32(stsz + 12 + 4 * at_sample);
            if (off + size > len) return 0;
            keep(&samples[at_sample], t, p + off, size);
            off += size;
            while (!left && run + 1 < be32(stts + 4)) run++, left = be32(stts + 8 + 8 * run);
            t += be32(stts + 12 + 8 * run);
            left--;
        }
    }
    return (int)n;
}

/* of a file cut off, by its fragments */
static int meta_fragments(const uint8_t *p, size_t len)
{
    int n = 0;
    for (size_t at = 0; at + 8 <= len; at += be32(p + at)) {
        const uint32_t size = be32(p + at);
        if (size < 8 || at + size > len) break;
        if (memcmp(p + at + 4, "moof", 4)) continue;
        for (size_t a = at + 8; a < at + size; a += be32(p + a)) {
            if (memcmp(p + a + 4, "traf", 4)) continue;
            const uint8_t *tfhd = p + a + 8, *tfdt = tfhd + be32(tfhd), *trun = tfdt + be32(tfdt);
            if (be32(tfhd + 12) != 2) continue;
            uint64_t t = (uint64_t)be32(tfdt + 12) << 32 | be32(tfdt + 16);
            size_t off = at + be32(trun + 16);
            for (uint32_t i = 0; i < be32(trun + 12) && n < 8; i++) {
                const uint32_t dur = be32(trun + 20 + 8 * i), bytes = be32(trun + 24 + 8 * i);
                if (off + bytes > len) return n;
                keep(&samples[n++], t, p + off, bytes);
                off += bytes, t += dur;
            }
        }
    }
    return n;
}

static void check_telemetry(int n)
{
    CHECK(n == 3);
    if (n != 3) return;
    const char *h = samples[0].s, *a = samples[1].s, *b = samples[2].s;
    CHECK(samples[0].at == 0);
    CHECK(!strncmp(h, "{\"format\":\"fpvos.recording\",\"version\":1,\"source\":\"camera\",\"hud_in_picture\":false,", 81));
    CHECK(strstr(h, "\"board\":\"zv") && strstr(h, "\"tracks\":{\"video\":1,\"gpmf\":null,\"overlay\":null,\"meta\":2}}"));
    CHECK(samples[1].at >= 9000 && samples[2].at >= samples[1].at + 9000);
    CHECK(samples[1].at > 150 * 1800 && samples[2].at < 190 * 1800);
    CHECK(strstr(a, "\"flight.pack_v\":16.20") && strstr(a, "\"link.air_power_mw\":201,\"link.bandwidth_step\":5,"));
    CHECK(strstr(a, "\"vrx.mcs\":8,") && strstr(a, "\"text\":{\"flight.mode\":\"ANGL\"}"));
    CHECK(!strstr(a, "imu.") && !strstr(a, "motion."));
    const char *msp = strstr(a, "\"msp\":[[");
    unsigned long long us = 0;
    CHECK(msp && sscanf(msp + 8, "%llu", &us) == 1 && us > 2900000 && us < 3800000);
    CHECK(msp && strstr(msp, ",182,\"03010241\"]]}"));
    CHECK(strstr(b, "\"flight.pack_v\":15.80") && !strstr(b, "vrx.mcs") && !strstr(b, "\"text\"") && !strstr(b, "\"msp\""));
}

static void wait_for(fpvos_srec *r, int on)
{
    for (int i = 0; i < 300 && fpvos_srec_active(r) != on; i++) usleep(10000);
}

static void touch(const char *path) { FILE *f = fopen(path, "w"); if (f) fclose(f); }

static int feed(const char *stream, const char *dir)
{
    size_t len, at = 0, n, au_from = 0, count = 0;
    uint8_t *p = slurp(stream, &len);
    char req[400];
    if (!p) return 1;
    mkdir(dir, 0777);
    snprintf(req, sizeof req, "%s/request", dir);
    touch(req);
    fpvos_srec *r = fpvos_srec_new(req, dir, NULL, 1u << 30);
    wait_for(r, 1);
    const uint8_t *nal;
    int has_slice = 0, key = 0;
    size_t prev_end = 0;
    while ((n = next_nal(p, len, &at, &nal)) != 0) {
        const int type = nal[0] >> 1 & 0x3f, slice = type < 32;
        if (has_slice && ((slice && (nal[2] & 0x80)) || (type >= 32 && type <= 35) || type == 39)) {
            fpvos_srec_au(r, p + au_from, prev_end - au_from, key, count++ * 1000000ull / 60u);
            au_from = prev_end, has_slice = 0, key = 0;
            usleep(1000);
        }
        if (slice) has_slice = 1;
        if (type >= 16 && type <= 23) key = 1;
        prev_end = (size_t)(nal - p) + n;
    }
    fpvos_srec_au(r, p + au_from, len - au_from, key, count++ * 1000000ull / 60u);
    fpvos_srec_free(r);
    free(p);
    printf("%zu pictures\n", count);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc == 3) return feed(argv[1], argv[2]);
    char dir[] = "/tmp/fpvos_srec_XXXXXX";
    if (!mkdtemp(dir)) return 1;
    char req[400], media[400], one[500], two[500];
    snprintf(req, sizeof req, "%s/request", dir);
    snprintf(media, sizeof media, "%s/DCIM/100MEDIA", dir);
    snprintf(one, sizeof one, "%s/DJI_0001.MP4", media);
    snprintf(two, sizeof two, "%s/DJI_0002.MP4", media);
    uint8_t au_buf[256];

    fpvos_srec *r = fpvos_srec_new(req, media, "/nowhere/card", 1u << 30);
    touch(req);
    for (int i = 0; i < 100 && access(req, F_OK) == 0; i++) usleep(10000);
    CHECK(fpvos_ui_hud_live_dbm(150, 21.6f) == 21);       /* wobble over the level set reads as the level */
    CHECK(fpvos_ui_hud_live_dbm(150, 22.0f) == 21);
    CHECK(fpvos_ui_hud_live_dbm(150, 22.6f) == 23);       /* more than that is shown */
    CHECK(fpvos_ui_hud_live_dbm(150, 19.4f) == 19);
    CHECK(fpvos_ui_hud_live_dbm(0, 21.6f) == 22);
    CHECK(fpvos_ui_hud_live_dbm(150, 0.0f) == 0);
    CHECK(fpvos_ui_hud_range(8, 20, 201, 22) == 11);      /* the HUD's range left, as fpvOS has it */
    CHECK(fpvos_ui_hud_range(6, 20, 501, 26) == 8);
    CHECK(fpvos_ui_hud_range(5, 5, 201, 22) == 5);
    CHECK(fpvos_ui_hud_range(3, 5, 201, 22) == 3);
    CHECK(fpvos_ui_hud_range(5, 5, 201, 13) == 9);        /* power still to add counts */
    CHECK(fpvos_ui_hud_range(-99, 20, 201, 22) == -1);
    CHECK(fpvos_ui_hud_range(8, 20, 4001, 35) == 7);      /* 4 W AUTO: at its cap, measured against that cap */
    CHECK(fpvos_ui_hud_range(8, 20, 4001, 26) == 10);     /* 9 dB still to add */
    { /* the readings held 250 ms, as fpvOS's */
        fpvos_ui_hud_hold h = { 0 };
        fpvos_ui_hud_data d = fpvos_ui_hud_none();
        d.pack_mv = 16000, d.kbps = 8000, d.range_blocks = 10;
        CHECK(fpvos_ui_hud_hold_apply(&h, &d, 1000000u) == 0 && d.pack_mv == 16000);
        d.pack_mv = 15800, d.kbps = 7000;
        CHECK(fpvos_ui_hud_hold_apply(&h, &d, 1100000u) == 150000 && d.pack_mv == 16000 && d.kbps == 8000);
        d.pack_mv = 15600, d.range_blocks = 3; /* the link warning comes: at once */
        CHECK(fpvos_ui_hud_hold_apply(&h, &d, 1150000u) == 0 && d.pack_mv == 15600 && d.range_blocks == 3);
        d.pack_mv = 15500;
        CHECK(fpvos_ui_hud_hold_apply(&h, &d, 1400000u) == 0 && d.pack_mv == 15500);
        CHECK(fpvos_ui_hud_hold_apply(&h, &d, 1450000u) == 0); /* nothing newer: nothing to come back for */
    }
    CHECK(fpvos_ui_hud_air_mw(200, 24, 0) == 316);       /* the power it transmits now, not the level set */
    CHECK(fpvos_ui_hud_air_mw(200, 0, 0) == 200);
    CHECK(fpvos_ui_hud_air_mw(200, 0, 1) == 25);         /* standby without a report: 13 dBm */
    CHECK(fpvos_ui_hud_air_mw(0, 0, 0) == -1);
    CHECK(fpvos_ui_hud_air_mw(0, 20, 0) == 126);
    fpvos_ui_hud_sag sag = { 0 };
    CHECK(fpvos_ui_hud_sag_mv(&sag, 4000.0f, 1000000u) == 0);
    const int under = fpvos_ui_hud_sag_mv(&sag, 3700.0f, 1250000u);
    CHECK(under > 280 && under < 300);                /* the average has moved 1/40 of the way */
    CHECK(fpvos_ui_hud_sag_mv(&sag, 3700.0f, 9000000u) == 0); /* 5 s without a reading: anew */
    static ar8030_osd_screen scr;
    memset(&scr, 0, sizeof scr);
    CHECK(fpvos_ui_osd_read(&scr).warn == 0);
    memcpy(&scr.cell[3][10], "LOW BATTERY", 11);
    CHECK(fpvos_ui_osd_read(&scr).warn == 1);
    memcpy(&scr.cell[4][10], "LAND NOW", 8);
    CHECK(fpvos_ui_osd_read(&scr).warn == 2);
    fpvos_ui_hud_data w = fpvos_ui_hud_none();
    CHECK(fpvos_ui_hud_link_warn(&w) == 0);
    w.range_blocks = 7; CHECK(fpvos_ui_hud_link_warn(&w) == 1);
    w.range_blocks = 4; CHECK(fpvos_ui_hud_link_warn(&w) == 2);
    w.range_blocks = 11, w.frozen = 1; CHECK(fpvos_ui_hud_link_warn(&w) == 2);
    CHECK(access(req, F_OK) != 0);              /* no card: refused */
    CHECK(!fpvos_srec_active(r));
    CHECK(access(media, F_OK) != 0);            /* and nothing made where it should be */
    fpvos_srec_free(r);

    r = fpvos_srec_new(req, media, NULL, 1u << 30);
    fpvos_srec_au(r, au_buf, make_au(au_buf, 1, 1280, 720, 1), 1, 0); /* not asked for yet */
    touch(req);
    wait_for(r, 1);
    CHECK(fpvos_srec_active(r));
    usleep(150000);
    CHECK(fpvos_srec_wants_key(r));
    fpvos_srec_au(r, au_buf, make_au(au_buf, 0, 1280, 720, 2), 0, 1000); /* before the keyframe: left out */
    const uint64_t t0 = 5000000;
    for (int i = 0; i < 150; i++) {
        const size_t n = make_au(au_buf, i == 0, 1280, 720, i + 1);
        fpvos_srec_au(r, au_buf, n, i == 0, t0 + (uint64_t)i * 20000u);
    }
    usleep(1300000);                            /* idle: all of it goes to the card */
    CHECK(!fpvos_srec_wants_key(r));

    fpvos_ui_hud_data d = fpvos_ui_hud_none();
    d.pack_mv = 16200, d.cells = 4, d.amps_ca = 1250, d.armed = 1, d.flight_s = 93, d.rec_s = 89;
    strcpy(d.mode, "ANGL");
    d.dist_m = 120, d.rc_lq = 98, d.link_pct = 87, d.kbps = 7500, d.latency_ms = 60, d.fps = 60, d.pic_h = 1080;
    d.mhz = 5839, d.width_mhz = 40, d.air_mw = 200, d.air_auto = 1, d.air_temp_c = 61, d.goggles_temp_c = 57, d.channel = 8;
    const fpvos_srec_more more = { .linked = 1, .osd_fresh = 1, .mcs = 6, .video_width = 1920, .sats = -1 };
    int i = 150;                                /* pictures at the rate they are taken, with readings among them */
#define RUN(k) do { for (int e = i + (k); i < e; i++) { \
        const size_t n = make_au(au_buf, 0, 1280, 720, 1); \
        fpvos_srec_au(r, au_buf, n, 0, t0 + (uint64_t)i * 20000u); \
        usleep(20000); } } while (0)
    static const uint8_t draw[4] = { 3, 1, 2, 'A' };
    RUN(10);
    fpvos_srec_msp(r, 182, draw, sizeof draw);
    fpvos_srec_readings(r, &d, &more);
    RUN(10);
    fpvos_srec_readings(r, &d, &more);          /* nothing changed: no sample */
    RUN(5);
    d.pack_mv = 15800;
    fpvos_srec_readings(r, &d, &more);
    RUN(15);
    usleep(1300000);

    size_t len;
    char names[256];
    uint8_t *p = slurp(one, &len);              /* as after a power cut */
    CHECK(p != NULL);
    if (p) {
        CHECK(tops(p, len, names, sizeof names));
        CHECK(!strncmp(names, "ftyp free moov moof mdat moof mdat ", 35));
        check_telemetry(meta_fragments(p, len));
        free(p);
    }

    (void)unlink(req);
    wait_for(r, 0);
    usleep(100000);
    p = slurp(one, &len);
    CHECK(p != NULL);
    if (p) {
        CHECK(tops(p, len, names, sizeof names));
        CHECK(!strcmp(names, "ftyp mdat moov "));
        const uint8_t *stsz = indexed(p, len, "stsz"), *stts = indexed(p, len, "stts"), *mvhd = find(p, len, "mvhd");
        const uint8_t *co64 = indexed(p, len, "co64"), *tkhd = indexed(p, len, "tkhd");
        CHECK(stsz && be32(stsz + 8) == 190);
        CHECK(stts && be32(stts + 4) == 1 && be32(stts + 8) == 190 && be32(stts + 12) == 1800);
        CHECK(mvhd && be32(mvhd + 16) == 190 * 1800);
        CHECK(tkhd && be32(tkhd + 76) == 1280u << 16 && be32(tkhd + 80) == 720u << 16);
        CHECK(indexed(p, len, "mett") != NULL && find(p, len, "application/vnd.fpvos.meta+json") != NULL);
        check_telemetry(meta_index(p, len));
        CHECK(co64 != NULL);
        if (co64 && be32(co64 + 4) >= 1) {      /* the first picture: its slice, behind its length */
            const uint64_t off = (uint64_t)be32(co64 + 8) << 32 | be32(co64 + 12);
            CHECK(off + 9 < len && be32(p + off) == 5 && p[off + 4] == 19 << 1 && p[off + 7] == 1);
        }
        free(p);
    }

    snprintf(two, sizeof two, "%.470s.telemetry.jsonl", one);
    CHECK(access(two, F_OK) != 0);              /* nothing beside the file */
    snprintf(two, sizeof two, "%s/DJI_0002.MP4", media);

    touch(req);                                 /* again, then another size: a file for each */
    wait_for(r, 1);
    fpvos_srec_au(r, au_buf, make_au(au_buf, 1, 1920, 1080, 1), 1, 0);
    static uint8_t chatter[1000];               /* a chatty flight controller: a sample holds 64 KiB of it at most */
    for (int k = 0; k < 100; k++) fpvos_srec_msp(r, 1, chatter, sizeof chatter);
    fpvos_srec_au(r, au_buf, make_au(au_buf, 1, 1280, 720, 1), 1, 16667);
    fpvos_srec_free(r);                         /* the session ends */
    p = slurp(two, &len);
    CHECK(p != NULL);
    if (p) {
        const uint8_t *tkhd = indexed(p, len, "tkhd");
        CHECK(tkhd && be32(tkhd + 76) == 1920u << 16);
        const int ns = meta_index(p, len);
        CHECK(ns == 2 && samples[1].n > 60000 && samples[1].n <= 66000 && strstr(samples[1].s, "\"msp\":[["));
        free(p);
    }
    snprintf(two, sizeof two, "%s/DJI_0003.MP4", media);
    CHECK(access(two, F_OK) == 0);

    char rm[600];
    snprintf(rm, sizeof rm, "rm -rf %s", dir);
    CHECK(system(rm) == 0);
    printf("fpvos_streamrec_test: %d checks, %d failed\n", checks, failed);
    return failed != 0;
}
