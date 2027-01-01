// SPDX-License-Identifier: AGPL-3.0-or-later
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/wait.h>

#define _GNU_SOURCE
#include <sys/socket.h>
#include <sys/un.h>
#include "../src/air.c"
#include "../src/home.c"
#include "../src/sum.c"
#include "../src/act.c"
#include "../src/addr.c"
#include "../src/config.c"
#include "../src/driver.c"
#include "../src/espnow.c"
#include "../src/msg.c"
#include "../src/netmod.c"
#include "../src/osd.c"
#include "../src/owner.c"
#include "../src/ptr.c"
#include "../src/ring.c"

static int failed;
#define CHECK(c, what) do { if (!(c)) { printf("FAIL %s (line %d)\n", what, __LINE__); failed = 1; } } while (0)

static int feed(msg_stream_t *s, const uint8_t *p, size_t n, msg_t_ *last) {
    int got = 0;
    msg_t_ m;
    for (size_t i = 0; i < n; i++)
        if (msg_feed(s, p[i], &m)) { got++; *last = m; }
    return got;
}

static size_t packet(uint8_t *p, uint16_t function, const uint8_t *d, size_t size) {
    p[0] = '$'; p[1] = 'X'; p[2] = '<'; p[3] = 0;
    p[4] = (uint8_t)function; p[5] = (uint8_t)(function >> 8);
    p[6] = (uint8_t)size; p[7] = (uint8_t)(size >> 8);
    memcpy(p + 8, d, size);
    p[8 + size] = crc8_d5(p + 3, 5 + size);
    return 9 + size;
}

static void parsing(void) {
    /* read from a backpack's port while a radio sent VTx: R1, then R5 */
    static const uint8_t real[] = { 0x24, 0x58, 0x3c, 0x00, 0x59, 0x00, 0x02, 0x00, 0x20, 0x00, 0xc0,
                                    0x24, 0x58, 0x3c, 0x00, 0x59, 0x00, 0x02, 0x00, 0x24, 0x00, 0xec };
    msg_stream_t s = { .n = 0 };
    msg_t_ m;
    CHECK(feed(&s, real, 11, &m) == 1 && m.kind == MSG_CHANNEL && m.band == 'R' && m.channel == 0 && m.mhz == 5658, "R1 as received");
    CHECK(feed(&s, real + 11, 11, &m) == 1 && m.band == 'R' && m.channel == 4 && m.mhz == 5806, "R5 as received");
    CHECK(feed(&s, real, sizeof real, &m) == 2, "two in a row");

    static const char text[] = "BOOT:MODE=BACKPACK\r\n$ $X noise $X<";
    CHECK(feed(&s, (const uint8_t *)text, strlen(text), &m) == 0, "text is nothing");
    memset(&s, 0, sizeof s);
    CHECK(feed(&s, (const uint8_t *)"ACK:HELLO\n$$", 12, &m) == 0 && feed(&s, real + 1, 10, &m) == 1, "resynchronises on a $");

    uint8_t f[64];
    const uint8_t f5800[] = { 0xa8, 0x16 }, rec[] = { 1, 0, 0 }, off[] = { 0, 30, 0 }, r5[] = { 36, 0 };
    CHECK(feed(&s, f, packet(f, MSP_SET_VTX_CONFIG, f5800, 2), &m) == 1 && m.mhz == 5800 && m.band == 'F' && m.channel == 3, "a frequency: F4");
    CHECK(feed(&s, f, packet(f, MSP_RECORDING_STATE, rec, 3), &m) == 1 && m.kind == MSG_RECORD && m.record == 1 && !m.delay_s, "record");
    CHECK(feed(&s, f, packet(f, MSP_RECORDING_STATE, off, 3), &m) == 1 && m.record == 0 && m.delay_s == 30, "stop in 30 s");
    CHECK(feed(&s, f, packet(f, 0x00b6, r5, 2), &m) == 1 && m.kind == MSG_OTHER, "another function");
    const uint8_t i36[] = { 36 }, i48[] = { 48 };
    CHECK(feed(&s, f, packet(f, MSP_SET_CHANNEL_INDEX, i36, 1), &m) == 1 && m.kind == MSG_CHANNEL && m.band == 'R' && m.channel == 4, "an index: R5");
    CHECK(feed(&s, f, packet(f, MSP_SET_CHANNEL_INDEX, i48, 1), &m) == 1 && m.kind == MSG_OTHER, "past the table");

    msg_t_ one, two;
    feed(&s, f, packet(f, MSP_SET_VTX_CONFIG, r5, 2), &one);
    feed(&s, f, packet(f, MSP_SET_VTX_CONFIG, r5, 2), &two);
    CHECK(msg_same(&one, &two), "said again");
    feed(&s, f, packet(f, MSP_SET_VTX_CONFIG, f5800, 2), &two);
    CHECK(!msg_same(&one, &two), "another channel");

    const size_t n = packet(f, MSP_SET_VTX_CONFIG, r5, 2);
    f[n - 1] ^= 1;
    CHECK(feed(&s, f, n, &m) == 0, "a bad checksum");
}

/* An action frame as an ExpressLRS TX backpack sends one: from and to the UID */
static size_t air(uint8_t *f, const uint8_t uid[6], const uint8_t *body, size_t n) {
    static const uint8_t oui[] = { 0x18, 0xfe, 0x34 };
    memset(f, 0, 24);
    f[0] = 0xd0;
    memcpy(f + 4, uid, 6);
    memcpy(f + 10, uid, 6);
    memset(f + 16, 0xff, 6);
    size_t at = 24;
    f[at++] = 0x7f;
    memcpy(f + at, oui, 3); at += 3;
    memcpy(f + at, "rand", 4); at += 4;
    f[at++] = 0xdd;
    f[at++] = (uint8_t)(n + 5);
    memcpy(f + at, oui, 3); at += 3;
    f[at++] = 4;
    f[at++] = 1;
    memcpy(f + at, body, n);
    return at + n;
}

/* from Python's hashlib */
static const uint8_t UID_TEST[6] = { 0x84, 0x4b, 0xb5, 0xa2, 0x68, 0xd7 };
static const uint8_t UID_LONG[6] = { 0xe4, 0x03, 0xe2, 0xac, 0x99, 0xa9 };

static void espnow(void) {
    uint8_t uid[6];
    espnow_uid("test phrase", uid);
    CHECK(!memcmp(uid, UID_TEST, 6), "the UID of a bind phrase");
    char long_[60];
    memset(long_, 'a', sizeof long_ - 1);
    long_[sizeof long_ - 1] = 0;
    espnow_uid(long_, uid);
    CHECK(!memcmp(uid, UID_LONG, 6), "a phrase past one MD5 block");
    static const uint8_t six[6] = { 18, 52, 86, 120, 154, 188 }, four[6] = { 0, 0, 86, 120, 154, 188 };
    espnow_uid("18,52,86,120,154,188", uid);
    CHECK(!memcmp(uid, six, 6), "a UID typed as numbers");
    espnow_uid(" 86, 120,154 ,188 ", uid);
    CHECK(!memcmp(uid, four, 6), "of four, with spaces");
    static const char *const phrases[] = { "1,2,3", "1,2,3,4,5,6,7", "1,2,3,256", "1,2,3,4,", "1,2,,3,4", "1 2,3,4,5", "1,2,3,x", "1234", "", "," };
    for (size_t i = 0; i < sizeof phrases / sizeof *phrases; i++) CHECK(!literal(phrases[i], uid), phrases[i]);

    uint8_t f[128], msg[32], other[6] = { 2, 2, 2, 2, 2, 2 };
    const uint8_t r5[] = { 36, 0 };
    const size_t len = packet(msg, MSP_SET_VTX_CONFIG, r5, 2), n = air(f, uid, msg, len);
    const uint8_t *body;
    size_t size;
    CHECK(espnow_body(f, n, uid, &body, &size) && size == len && !memcmp(body, msg, len), "the message in a frame");
    CHECK(!espnow_body(f, n, other, &body, &size), "another sender");
    /* a radio's backpack and a race timer's (Tx_main.cpp, Timer_main.cpp) send to the UID they send from */
    memset(f + 4, 0xff, 6);
    CHECK(!espnow_body(f, n, uid, &body, &size), "to everyone, from the UID: only a bind packet goes so");
    memcpy(f + 4, uid, 6);
    for (size_t cut = 0; cut < n; cut++) {                  /* exactly sized: the sanitiser sees a read past it */
        uint8_t *part = malloc(cut ? cut : 1);
        memcpy(part, f, cut);
        CHECK(!espnow_body(part, cut, uid, &body, &size), "a frame cut short");
        free(part);
    }
    f[0] = 0x80;
    CHECK(!espnow_body(f, n, uid, &body, &size), "not an action frame");
    f[0] = 0xd0;
    f[24] = 4;
    CHECK(!espnow_body(f, n, uid, &body, &size), "not a vendor action");
    f[24] = 0x7f;
    f[33] = 200;
    CHECK(!espnow_body(f, n, uid, &body, &size), "a length past the end");
}

static void put_file(const char *dir, const char *name, const char *text) {
    char p[256];
    path_of(p, sizeof p, dir, name);
    CHECK(replace(p, text, strlen(text)) == 0, name);
}
static const char *file(const char *dir, const char *name) {
    static char p[256], out[1024];
    path_of(p, sizeof p, dir, name);
    const int fd = open(p, O_RDONLY | O_CLOEXEC);
    const ssize_t n = fd < 0 ? 0 : read(fd, out, sizeof out - 1);
    if (fd >= 0) close(fd);
    out[n > 0 ? n : 0] = 0;
    return out;
}

/* On in this power-on, or in an earlier one, or not (mode_now.h) */
static void is_now(const char *dir, const char *boot) {
    char p[256];
    path_of(p, sizeof p, dir, TG_BACKPACK_ANALOG_ON_FILE);
    unlink(p);
    if (boot) put_file(dir, TG_BACKPACK_ANALOG_ON_FILE, boot);
}
static void now_on(const char *dir) {
    char boot[64];
    mode_line(MODE_BOOT_ID, boot, sizeof boot);
    is_now(dir, boot);
}

static void acting(const char *dir) {
    is_now(dir, NULL);
    char said[96];
    msg_t_ r5 = { .kind = MSG_CHANNEL, .band = 'R', .channel = 4, .mhz = 5806 };
    put_file(dir, "analog.conf", "mode=0\nband=R\nchannel=0\nfreq_mhz=5658\nlocked=1\nother=kept\n");
    act_channel(dir, &r5, said, sizeof said);
    CHECK(strstr(file(dir, "analog.conf"), "band=R\nchannel=4\nfreq_mhz=5806\n"), "the channel is kept");
    CHECK(strstr(file(dir, "analog.conf"), "other=kept") && strstr(file(dir, "analog.conf"), "mode=0"), "the rest is untouched");
    CHECK(!*file(dir, "analog.cmd"), "analog off: no command, which would start it");

    put_file(dir, "analog.conf", "mode=1\nband=R\nchannel=0\nfreq_mhz=5658\nlocked=1\n");
    is_now(dir, "another power-on");
    act_channel(dir, &r5, said, sizeof said);
    CHECK(!*file(dir, "analog.cmd") && strstr(said, "kept for analog"), "on before the goggles were off: no command");
    put_file(dir, "analog.conf", "mode=0\nband=R\nchannel=0\nfreq_mhz=5658\nlocked=1\n");
    now_on(dir);
    act_channel(dir, &r5, said, sizeof said);
    CHECK(!strcmp(file(dir, "analog.cmd"), "set-mode analog band R ch 5 freq 5806\n"), "analog on: tuned");
    put_file(dir, "analog.cmd", "");
    act_channel(dir, &r5, said, sizeof said);
    CHECK(!*file(dir, "analog.cmd"), "the same again tunes nothing");
    put_file(dir, "analog.home", "1");          /* the home screen has sent another one, which is not in the conf yet */
    act_channel(dir, &r5, said, sizeof said);
    CHECK(!strcmp(file(dir, "analog.cmd"), "set-mode analog band R ch 5 freq 5806\n") && !*file(dir, "analog.home"), "back to the old one: tuned");
    put_file(dir, "analog.cmd", "");
    act_channel(dir, &r5, said, sizeof said);
    CHECK(!*file(dir, "analog.cmd"), "and once only");

    char cmd[256];
    msg_t_ r1 = { .kind = MSG_CHANNEL, .band = 'R', .channel = 0, .mhz = 5658 };
    path_of(cmd, sizeof cmd, dir, "analog.cmd");
    unlink(cmd);
    mkdir(cmd, 0755);                           /* it cannot be written */
    act_channel(dir, &r1, said, sizeof said);
    CHECK(strstr(said, "not sent"), "the command is refused");
    rmdir(cmd);
    act_channel(dir, &r1, said, sizeof said);
    CHECK(!strcmp(file(dir, "analog.cmd"), "set-mode analog band R ch 1 freq 5658\n"), "the same again sends what was not");
    act_channel(dir, &r5, said, sizeof said);
    put_file(dir, "analog.cmd", "");

    msg_t_ low = { .kind = MSG_CHANNEL, .band = 'L', .channel = 0, .mhz = 5333 };
    act_channel(dir, &low, said, sizeof said);
    CHECK(!*file(dir, "analog.cmd") && strstr(file(dir, "analog.conf"), "freq_mhz=5806"), "out of the radio's range");

    act_record(dir, 1, said, sizeof said);
    CHECK(!strcmp(file(dir, "rec-toggle"), "on") && !strcmp(said, "REC start passed to Analog FPV"), "record: asked, not claimed");
    act_record(dir, 0, said, sizeof said);
    CHECK(!strcmp(file(dir, "rec-toggle"), "off") && !strcmp(said, "REC stop passed to Analog FPV"), "stop");
    put_file(dir, "rec-toggle", "");
    is_now(dir, NULL);
    act_record(dir, 1, said, sizeof said);
    CHECK(!*file(dir, "rec-toggle") && strstr(said, "analog is off"), "analog off records nothing");
}

/* The rules of the core for its settings: the good lines stay, a copy first, and what cannot be read is left alone */
static void damaged(const char *dir) {
    static const char whole[] = "mode=1\nother=kept\nx=\0\0\0\nlast=kept\n";
    char p[256], c[256], said[96], was[64];
    const msg_t_ r5 = { .kind = MSG_CHANNEL, .band = 'R', .channel = 4, .mhz = 5806 };
    path_of(p, sizeof p, dir, "analog.conf");
    path_of(c, sizeof c, dir, "analog.conf.broken");
    unlink(c);
    CHECK(replace(p, whole, sizeof whole - 1) == 0, "a damaged one");
    act_channel(dir, &r5, said, sizeof said);
    CHECK(strstr(file(dir, "analog.conf"), "mode=1\nother=kept\nlast=kept\nband=R\nchannel=4\n"), "behind a zero nothing is lost");
    const int fd = open(c, O_RDONLY);
    CHECK(fd >= 0 && read(fd, was, sizeof was) == (ssize_t)sizeof whole - 1 && !memcmp(was, whole, sizeof whole - 1), "the copy");
    if (fd >= 0) close(fd);
    act_channel(dir, &r5, said, sizeof said);
    CHECK(strstr(said, "already there"), "whole again");

    put_file(dir, "rec-toggle", "");
    CHECK(replace(p, "\0\0\nmode=1\n", 10) == 0, "another one");
    now_on(dir);
    act_record(dir, 1, said, sizeof said);
    CHECK(!strcmp(file(dir, "rec-toggle"), "on"), "record: analog is on, whatever the file is");
    path_of(c, sizeof c, dir, "analog.conf.broken2");
    CHECK(access(c, F_OK) != 0, "only looked at: no copy");

    if (geteuid() != 0) {
        put_file(dir, "analog.conf", "mode=0\nother=kept\n");
        chmod(p, 0);
        act_channel(dir, &r5, said, sizeof said);
        chmod(p, 0644);
        CHECK(strstr(said, "cannot be read") && !strcmp(file(dir, "analog.conf"), "mode=0\nother=kept\n"), "one that cannot be read stays");
    }
    unlink(p);
}

static void radio_rec(void) {
    int asked = 0;
    CHECK(!act_record_wanted(&asked, 0), "the stop a radio says as it boots is not ours");
    CHECK(act_record_wanted(&asked, 1) && act_record_wanted(&asked, 1), "a start, repeated");
    CHECK(act_record_wanted(&asked, 0), "the stop of the radio's own start");
    CHECK(!act_record_wanted(&asked, 0), "and its repeats");
}

static void send_osd(osd_t *o, const uint8_t *d, size_t n, long long now) {
    uint8_t f[128];
    msg_stream_t s = { .n = 0 };
    msg_t_ m;
    CHECK(feed(&s, f, packet(f, MSP_ELRS_SET_OSD, d, n), &m) == 1 && m.kind == MSG_OSD, "an OSD message");
    osd_take(o, &m, now);
}

/* what the picture would draw: 1 and the row's text, 0 when nothing new was left for it */
static int picture(const osd_file_t *f, uint32_t *seen, int row, char out[OSD_COLS + 1]) {
    static char cell[OSD_ROWS][OSD_COLS];
    if (!osd_file_read(f, seen, cell)) return 0;
    for (int c = 0; c < OSD_COLS; c++) out[c] = cell[row][c] ? cell[row][c] : '.';
    out[OSD_COLS] = 0;
    return 1;
}

static void osd_messages(const char *dir) {
    static const uint8_t clear[] = { MSP_OSD_CLEAR }, draw[] = { MSP_OSD_DRAW }, beat[] = { 0 },
                         hello[] = { MSP_OSD_WRITE, 2, 1, 0, 'L', 'A', 'P', ' ', '1' },
                         end[] = { MSP_OSD_WRITE, 2, OSD_COLS - 2, 0, 'A', 'B', 'C', 'D' },
                         outside[] = { MSP_OSD_WRITE, OSD_ROWS, 0, 0, 'x' };
    char path[256], row[OSD_COLS + 1];
    path_of(path, sizeof path, dir, "osd");
    static osd_t o;
    osd_open(&o, path);
    const osd_file_t *f = osd_file_map(path);
    CHECK(o.file && f, "the file is there");
    if (!o.file || !f) return;
    uint32_t seen = 0;
    CHECK(picture(f, &seen, 2, row) && row[1] == '.', "blank at first");

    send_osd(&o, clear, sizeof clear, 1000);
    send_osd(&o, hello, sizeof hello, 1000);
    CHECK(!picture(f, &seen, 2, row), "nothing shows before the draw");
    send_osd(&o, draw, sizeof draw, 1001);
    CHECK(picture(f, &seen, 2, row) && !strncmp(row, ".LAP 1.", 7), "the text, where it was written");
    osd_due(&o, 100000);
    CHECK(!picture(f, &seen, 2, row), "nothing waits after a draw");

    send_osd(&o, end, sizeof end, 2000);
    send_osd(&o, outside, sizeof outside, 2000);
    osd_due(&o, 2000 + TG_BACKPACK_OSD_DRAW_MS - 1);
    CHECK(!picture(f, &seen, 2, row), "the draw may still come");
    osd_due(&o, 2000 + TG_BACKPACK_OSD_DRAW_MS);
    CHECK(picture(f, &seen, 2, row) && !strcmp(row + OSD_COLS - 3, ".AB"), "a lost draw: shown anyway, cut at the edge");

    send_osd(&o, clear, sizeof clear, 3000);
    send_osd(&o, draw, sizeof draw, 3000);
    CHECK(picture(f, &seen, 2, row) && row[1] == '.', "cleared");

    uint8_t p[32];
    msg_stream_t s = { .n = 0 };
    msg_t_ m;
    CHECK(feed(&s, p, packet(p, MSP_ELRS_SET_OSD, beat, sizeof beat), &m) == 1 && m.kind == MSG_OTHER, "another subcommand");
    CHECK(feed(&s, p, packet(p, MSP_ELRS_SET_OSD, hello, 3), &m) == 1 && m.kind == MSG_OTHER, "a write cut short");

    send_osd(&o, hello, sizeof hello, 4000);
    send_osd(&o, draw, sizeof draw, 4000);
    osd_blank(&o);
    CHECK(picture(f, &seen, 2, row) && row[1] == '.', "blanked at once");

    send_osd(&o, hello, sizeof hello, 5000);
    send_osd(&o, hello, sizeof hello, 5000 + TG_BACKPACK_OSD_DRAW_MS - 1);
    osd_due(&o, 5000 + TG_BACKPACK_OSD_DRAW_MS);
    CHECK(picture(f, &seen, 2, row) && !strncmp(row, ".LAP 1.", 7), "writes without a draw do not put it off for ever");

    static osd_t late;
    char away[256], dir2[256], in[300];
    path_of(dir2, sizeof dir2, dir, "later");
    path_of(away, sizeof away, dir2, "osd");
    osd_open(&late, away);
    send_osd(&late, hello, sizeof hello, 6000);
    send_osd(&late, draw, sizeof draw, 6000);
    CHECK(!late.file && late.changed, "no folder yet: the text waits");
    snprintf(in, sizeof in, "%s", dir2);
    mkdir(in, 0755);
    osd_due(&late, 7000);
    CHECK(late.file && !late.changed, "and is left there once it can be");
    osd_close(&late);
}

/* the radio, shared with the network mod */
static void sharing(const char *dir) {
    char run[256], net[256], state[280], p[300], me[80], text[200];
    path_of(run, sizeof run, dir, "backpack");
    path_of(net, sizeof net, dir, TG_NETWORK_MOD);
    mkdir(run, 0755);
    mkdir(net, 0755);
    path_of(p, sizeof p, run, TG_BACKPACK_RADIO_LOCK_FILE);
    CHECK(owner_take(run, 0) == 0 && owner_take(run, 0) == 0, "the lock, taken again");
    const int other = open(p, O_RDONLY);
    CHECK(other >= 0 && flock(other, LOCK_SH | LOCK_NB), "held: the network mod waits");
    owner_give();
    CHECK(flock(other, LOCK_SH | LOCK_NB) == 0, "given back");
    CHECK(owner_take(run, 0) == OWNER_HELD, "not while another holds it");
    CHECK(owner_take("/nowhere", 0) == -1, "nowhere to take it");
    close(other);
    CHECK(owner_take(run, 0) == 0, "then again");
    CHECK(!*file(run, TG_BACKPACK_RADIO_LOCK_FILE), "nothing changed yet");
    CHECK(owner_mark(1) == 0, "marked");
    owner_give();                               /* as a crash: the mark stays */
    CHECK(*file(run, TG_BACKPACK_RADIO_LOCK_FILE) && owner_take(run, 0) == 0, "the driver is still the copy");
    CHECK(owner_mark(0) == 0 && !*file(run, TG_BACKPACK_RADIO_LOCK_FILE), "given back: no mark");
    owner_give();
    CHECK(owner_mark(1) == -1, "not without the lock");
    CHECK(owner_take(run, 0) == 0 && !owner_marked(), "no mark: not the copy");
    CHECK(owner_mark(1) == 0 && owner_marked(), "this boot's mark: the copy");
    CHECK(ftruncate(g_lock, 0) == 0 && pwrite(g_lock, "another boot\n", 13, 0) == 13, "another boot's mark");  /* in the held file */
    CHECK(!owner_marked(), "another boot's mark: not the copy");
    owner_mark(0);
    owner_give();

    /* what giving the radio back needs, beside the lock */
    owner_record_t r = { .stock = 0, .has_mac = 1, .mac = { 0x40, 0x11, 0x22, 0x33, 0x44, 0x5f } }, back;
    CHECK(owner_record_save(run, &r) == 0 && owner_record_load(run, &back) == 0, "kept");
    CHECK(back.stock == 0 && back.has_mac && !memcmp(back.mac, r.mac, 6), "as it was");
    r.has_mac = 0;
    r.stock = 1;
    CHECK(owner_record_save(run, &r) == 0 && owner_record_load(run, &back) == 0 && back.stock == 1 && !back.has_mac, "no address yet");
    put_file(run, TG_BACKPACK_RADIO_RESTORE_FILE, "boot=another\nstock=0\nmac=401122334455\n");
    CHECK(owner_record_load(run, &back) == -1 && back.stock == 1 && !back.has_mac, "another boot's: nothing known");
    owner_record_drop(run);
    CHECK(owner_record_load(run, &back) == -1, "dropped");

    CHECK(owner_left(1, 0, 0) == LEFT_ALL && owner_left(1, 0, 1) == LEFT_ALL, "nobody has the radio: all of it");
    CHECK(owner_left(0, 1, 0) == LEFT_INTERFACE, "Network starting on the UID: its address first");
    CHECK(owner_left(0, 1, 1) == LEFT_WAIT, "Network starting on its own address: not touched");
    CHECK(owner_left(0, 0, 0) == LEFT_WAIT && owner_left(0, 0, 1) == LEFT_WAIT, "another Wi-Fi runs: later");

    /* the lock waits for a holder that lets go, and only so long */
    path_of(p, sizeof p, run, TG_BACKPACK_RADIO_LOCK_FILE);
    const int holder = open(p, O_RDWR);
    CHECK(flock(holder, LOCK_EX) == 0 && owner_take(run, 60) == OWNER_HELD, "still held after the wait");
    const pid_t child = fork();
    if (!child) { usleep(100000); _exit(0); }       /* its copy of the descriptor is the last one */
    close(holder);
    CHECK(owner_take(run, 5000) == 0, "let go during the wait");
    waitpid(child, NULL, 0);
    owner_give();

    path_of(state, sizeof state, net, TG_BACKPACK_RADIO_NETWORK_STATE_FILE);
    CHECK(!netmod_active(run), "no state file: no link");
    tg_status_self(me, sizeof me);
    snprintf(text, sizeof text, "state=starting\nlink=wifi\n%s", me);
    put_file(net, TG_BACKPACK_RADIO_NETWORK_STATE_FILE, text);
    CHECK(netmod_active(run), "a link coming up, its holder alive");
    put_file(net, TG_BACKPACK_RADIO_NETWORK_STATE_FILE, "state=up\npid=1\nstart=1\n");
    CHECK(!netmod_active(run), "what a holder long gone left");
    /* a state in a format of a later Network: its process says */
    put_file(net, TG_BACKPACK_RADIO_NETWORK_STATE_FILE, "{\"state\":\"up\"}\n");
    CHECK(!netmod_active(run), "names no holder, and no network process lives");
    int ready[2], done[2];
    CHECK(pipe(ready) == 0 && pipe(done) == 0, "pipes");
    const pid_t dying = fork();
    if (!dying) for (;;) pause();
    const int watched = owner_watch(dying);
    CHECK(watched >= 0 && !owner_ended(watched, 20), "a process that lives has not ended");
    kill(dying, SIGKILL);
    CHECK(owner_ended(watched, 5000), "a killed one ends, before anybody has reaped it");
    waitpid(dying, NULL, 0);
    CHECK(owner_watch(dying) < 0, "and then is nobody to watch");
    close(watched);

    const pid_t named = fork();
    if (!named) {
        char c = 0;
        close(done[1]);
        prctl(PR_SET_NAME, TG_NETWORK_MOD);
        if (write(ready[1], &c, 1) == 1 && read(done[0], &c, 1) >= 0) _exit(0);
        _exit(1);
    }
    char c;
    CHECK(read(ready[0], &c, 1) == 1 && netmod_active(run), "names no holder, but a network process lives");

    /* its lock */
    path_of(p, sizeof p, net, TG_BACKPACK_RADIO_NETWORK_STATE_FILE ".lock");
    const int theirs = open(p, O_RDWR | O_CREAT, 0644);
    CHECK(netmod_hold(run, 0) == 0 && flock(theirs, LOCK_EX | LOCK_NB), "held: Network waits");
    netmod_release();
    CHECK(flock(theirs, LOCK_EX | LOCK_NB) == 0 && netmod_hold(run, 40) == -1, "Network in its up or down");
    close(theirs);
    CHECK(netmod_hold(run, 0) == 0, "and out of it");
    netmod_release();
    unlink(p);
    CHECK(mkdir(p, 0755) == 0 && netmod_hold(run, 0) == 0, "no such lock any more: nothing to wait for");
    rmdir(p);
    path_of(p, sizeof p, dir, "alone");
    mkdir(p, 0755);
    path_of(text, sizeof text, p, "backpack");
    CHECK(netmod_hold(text, 0) == 0 && !netmod_active(text), "no Network");
    path_of(text, sizeof text, p, TG_NETWORK_MOD);
    CHECK(access(text, F_OK) != 0, "and nothing created for it");
    close(done[1]);
    waitpid(named, NULL, 0);

    path_of(p, sizeof p, net, TG_BACKPACK_RADIO_NETWORK_STATE_FILE);
    unlink(p);
    CHECK(symlink(p, p) == 0 && netmod_active(run), "a state that cannot be read is not a free radio");
    unlink(p);
}

/* The chip's packet memory, as far as it was found there */
#define MEM_AT 0x40300000u
#define MEM_SIZE 0x4a000u
static uint8_t mem[MEM_SIZE];
static int mem_dead, mem_outside, mem_full_reads;
static int mem_read(void *ctx, uint32_t addr, uint8_t *out, int words) {
    (void)ctx;
    if (mem_dead) return -1;
    if (addr < MEM_AT || addr + 4u * (uint32_t)words > MEM_AT + MEM_SIZE) { mem_outside = 1; return -1; }
    if (words > 8) mem_full_reads++;
    memcpy(out, mem + (addr - MEM_AT), 4u * (size_t)words);
    return 0;
}
/* a frame of the radio's, its sequence number and random bytes from seq */
static void land(uint32_t at, const uint8_t uid[6], int seq, const uint8_t *body, size_t n) {
    uint8_t *f = mem + (at - MEM_AT);
    air(f, uid, body, n);
    f[22] = (uint8_t)(seq << 4);
    f[23] = (uint8_t)(seq >> 4);
    f[28] = (uint8_t)seq;
}
/* polls: the bytes of the frames that show up, one mark each, in got */
static int drain(ring_t *r, int rounds, const uint8_t uid[6], char *got) {
    uint8_t f[RING_FRAME];
    int count = 0;
    for (int i = 0; i < rounds; i++) {
        const int n = ring_next(r, f);
        const uint8_t *body;
        size_t size;
        if (n > 0 && espnow_body(f, (size_t)n, uid, &body, &size)) got[count++] = (char)body[0];
    }
    got[count] = 0;
    return count;
}

static void ringing(void) {
    static const char *const first[] = TG_BACKPACK_RING_FIRST_BUFFERS;
    const uint32_t a = (uint32_t)strtoul(first[0], NULL, 16) + TG_BACKPACK_RING_FRAME_OFFSET,
                   b = (uint32_t)strtoul(first[4], NULL, 16) + TG_BACKPACK_RING_FRAME_OFFSET,
                   far = MEM_AT + 0x20000 + TG_BACKPACK_RING_BANK_FIRST + 30u * TG_BACKPACK_RING_BUFFER_SIZE + TG_BACKPACK_RING_FRAME_OFFSET;
    const uint8_t other[6] = { 2, 2, 2, 2, 2, 2 };
    static ring_t r;
    char got[64];
    memset(mem, 0, sizeof mem);
    land(a, UID_TEST, 7, (const uint8_t *)"o", 1);
    CHECK(ring_open(&r, UID_TEST, mem_read, NULL) == 0, "opened");
    CHECK(drain(&r, 100, UID_TEST, got) == 0, "what lay there before is old");

    land(b, UID_TEST, 8, (const uint8_t *)"a", 1);
    CHECK(drain(&r, 1, UID_TEST, got) == 1 && got[0] == 'a', "a frame in a buffer in use, the first round");
    CHECK(drain(&r, 100, UID_TEST, got) == 0, "and only once");

    land(a, UID_TEST, 8, (const uint8_t *)"a", 1);
    mem[a - MEM_AT + 1] = 0x08;
    CHECK(drain(&r, 100, UID_TEST, got) == 0, "the same frame retried, in another buffer");
    land(a, UID_TEST, 9, (const uint8_t *)"b", 1);
    mem[a - MEM_AT + 1] = 0x08;
    CHECK(drain(&r, 1, UID_TEST, got) == 1 && got[0] == 'b', "a retry that is the first to arrive");

    land(far, UID_TEST, 10, (const uint8_t *)"c", 1);
    CHECK(drain(&r, RING_SLOTS / TG_BACKPACK_RING_SWEEP + 1, UID_TEST, got) == 1 && got[0] == 'c', "a buffer not yet known: found by the sweep");
    land(far, UID_TEST, 11, (const uint8_t *)"d", 1);
    CHECK(drain(&r, 1, UID_TEST, got) == 1 && got[0] == 'd', "and read every round from then on");

    land(a, other, 12, (const uint8_t *)"x", 1);
    CHECK(drain(&r, 100, UID_TEST, got) == 0 && r.count.others == 1, "another pair's radio: counted once");
    for (int i = 0; i < 100; i++) {             /* long after it was first seen, the frame still lies in b */
        land(a, UID_TEST, 20 + i, (const uint8_t *)"e", 1);
        CHECK(drain(&r, 1, UID_TEST, got) == 1, "each new one");
    }
    CHECK(drain(&r, 100, UID_TEST, got) == 0, "a frame left in its buffer is never taken again");

    uint8_t longest[250];
    memset(longest, 'z', sizeof longest);
    land(a, UID_TEST, 500, longest, sizeof longest);
    uint8_t f[RING_FRAME];
    const uint8_t *body;
    size_t size;
    CHECK(ring_next(&r, f) == RING_FRAME && espnow_body(f, RING_FRAME, UID_TEST, &body, &size) && size == sizeof longest, "the longest ESP-NOW has");
    /* a burst: the buffers are read in their own order, not in the order sent */
    static const char *const all[] = TG_BACKPACK_RING_FIRST_BUFFERS;
    memset(mem, 0, sizeof mem);
    CHECK(ring_open(&r, UID_TEST, mem_read, NULL) == 0, "opened again");
    static const int order[] = { 4, 0, 6, 2 };          /* the buffer the 1st, 2nd... frame lands in */
    for (int i = 0; i < 4; i++)
        land((uint32_t)strtoul(all[order[i]], NULL, 16) + TG_BACKPACK_RING_FRAME_OFFSET, UID_TEST, 4094 + i & 0xfff,
             (const uint8_t *)&"wxyz"[i], 1);
    CHECK(drain(&r, 4, UID_TEST, got) == 4 && !strcmp(got, "wxyz"), "in the order sent, across the number's wrap");

    /* what is counted, and a frame that lay in a buffer not yet known while a newer one was given out */
    memset(mem, 0, sizeof mem);
    CHECK(ring_open(&r, UID_TEST, mem_read, NULL) == 0 && !r.count.heard, "nothing heard yet");
    land(a, UID_TEST, 4090, (const uint8_t *)"1", 1);
    CHECK(drain(&r, 1, UID_TEST, got) == 1 && r.count.heard == 1 && !r.count.missed, "the first says nothing about those before");
    land(a, UID_TEST, 1, (const uint8_t *)"2", 1);
    CHECK(drain(&r, 1, UID_TEST, got) == 1 && r.count.heard == 2 && r.count.missed == 6, "six are missing, across the wrap");
    land(far, UID_TEST, 0, (const uint8_t *)"3", 1);
    CHECK(drain(&r, RING_SWEEP, UID_TEST, got) == 0 && r.count.late == 1 && r.count.missed == 5, "one of them turns up too late: not given out");
    drain(&r, RING_SWEEP, UID_TEST, got);
    land(a, UID_TEST, 4090, (const uint8_t *)"4", 1);
    mem[a - MEM_AT + 29] = 1;                   /* new random bytes: a new frame */
    CHECK(drain(&r, 1, UID_TEST, got) == 1 && got[0] == '4', "after a while a lower number is a radio that started anew");

    CHECK(!mem_outside, "nothing is read outside the buffers");
    mem_dead = 1;
    CHECK(ring_next(&r, f) == -1, "a chip that cannot be read");
    CHECK(ring_open(&r, UID_TEST, mem_read, NULL) == -1, "nor opened");
    mem_dead = 0;
}

static void patching(const char *dir) {
    char src[256], dst[256], err[256], data[64];
    path_of(src, sizeof src, dir, "driver");
    path_of(dst, sizeof dst, dir, "driver.changed");
    memset(data, 'x', sizeof data);
    memcpy(data + 8, "\x01\x00\x00\x00", 4);
    const int fd0 = open(src, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd0 >= 0 && write(fd0, data, sizeof data) == sizeof data, "a driver");
    if (fd0 >= 0) close(fd0);
    memcpy(data + 20, "\x00\x00\x00\x94", 4);                 /* a call, BL */
    const int fd1 = open(src, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd1 >= 0 && write(fd1, data, sizeof data) == sizeof data, "a driver with a call");
    if (fd1 >= 0) close(fd1);
    const driver_word_t two[] = { { 8, 1, TG_BACKPACK_RADIO_LOG_LEVEL_NOW }, { 20, TG_BACKPACK_RADIO_CALL_WAS, TG_BACKPACK_RADIO_CALL_NOW } };
    CHECK(driver_patch(src, dst, sizeof data, two, 2, err, sizeof err) == 0, "changed");
    char got[65];
    const int fd = open(dst, O_RDONLY);
    CHECK(fd >= 0 && read(fd, got, sizeof got) == sizeof data, "the copy has its size");
    if (fd >= 0) close(fd);
    CHECK(!memcmp(got + 8, "\xff\xff\xff\xff", 4), "the level is below every message's");
    CHECK(!memcmp(got + 20, "\x1f\x20\x03\xd5", 4), "the call is a NOP");
    memcpy(got + 8, data + 8, 4);
    memcpy(got + 20, data + 20, 4);
    CHECK(!memcmp(got, data, sizeof data), "and nothing else is changed");
    const driver_word_t other[] = { { 8, 1, 0 }, { 20, 2, 0 } }, one[] = { { 8, 1, 0 } }, past[] = { { 8, 1, 0 }, { sizeof data - 2, 0, 0 } };
    CHECK(driver_patch(src, dst, sizeof data, other, 2, err, sizeof err) && access(dst, F_OK), "another word: refused");
    CHECK(driver_patch(src, dst, sizeof data - 1, one, 1, err, sizeof err), "a longer file: refused");
    CHECK(driver_patch(src, dst, sizeof data + 1, one, 1, err, sizeof err), "a shorter file: refused");
    CHECK(driver_patch(src, dst, sizeof data, past, 2, err, sizeof err), "an offset past the end: refused");

    /* into an open file, as into the memfd: left at its start for finit_module */
    const int mem = open(dst, O_RDWR | O_CREAT | O_TRUNC, 0600);
    CHECK(mem >= 0 && driver_patch_fd(src, mem, sizeof data, two, 2, err, sizeof err) == 0, "changed into a file descriptor");
    memset(got, 0, sizeof got);
    CHECK(mem >= 0 && read(mem, got, sizeof got) == sizeof data && !memcmp(got + 20, "\x1f\x20\x03\xd5", 4), "read from its start");
    if (mem >= 0) close(mem);
    unlink(dst);
}

/* It goes through in pieces of 65536 bytes: a word in two of them, one at the very end */
static void patching_in_pieces(const char *dir) {
    enum { SIZE = 65536 * 2 + 1000 };
    static uint8_t data[SIZE], got[SIZE + 1];
    char src[256], dst[256], err[256];
    path_of(src, sizeof src, dir, "driver");
    path_of(dst, sizeof dst, dir, "driver.changed");
    for (size_t i = 0; i < SIZE; i++) data[i] = (uint8_t)(i * 7 + i / 256);
    const driver_word_t w[] = { { 65534, 0, 0x04030201 }, { 131072, 0, 0x14131211 }, { SIZE - 4, 0, 0x24232221 } };
    for (size_t i = 0; i < 3; i++) memset(data + w[i].offset, 0, 4);
    const int fd0 = open(src, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd0 >= 0 && write(fd0, data, SIZE) == SIZE, "a large driver");
    if (fd0 >= 0) close(fd0);
    CHECK(driver_patch(src, dst, SIZE, w, 3, err, sizeof err) == 0, "changed in pieces");
    for (size_t i = 0; i < 3; i++) for (size_t b = 0; b < 4; b++) data[w[i].offset + b] = (uint8_t)(w[i].now >> (8 * b));
    const int fd = open(dst, O_RDONLY);
    CHECK(fd >= 0 && read(fd, got, sizeof got) == SIZE && !memcmp(got, data, SIZE), "each word whole, and nothing else");
    if (fd >= 0) close(fd);
    const int full = open(src, O_RDONLY);       // nothing can be written to it
    CHECK(full >= 0 && driver_patch_fd(src, full, SIZE, w, 3, err, sizeof err) == -1 && strstr(err, "cannot write"), "a copy that cannot be written");
    if (full >= 0) close(full);
    CHECK(driver_patch(src, dst, SIZE + 1, w, 3, err, sizeof err) == -1 && access(dst, F_OK) && strstr(err, src), "another size: no copy");
    unlink(dst);
}

static void write_text(const char *path, const char *text) {
    const int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text), path);
    if (fd >= 0) close(fd);
}

/* Whether an aircraft may be in the air: only what is surely safe is */
static void in_the_air(const char *dir) {
    char root[200], run[220], p[300], dji[300], text[400], boot[64];
    const char *why;
    snprintf(root, sizeof root, "%s/tinkerglass", dir);
    mkdir(root, 0755);
    static const char *const all[] = { "run", "data", "run/backpack", "run/radio", "run/analog", "data/analog" };
    for (size_t i = 0; i < sizeof all / sizeof *all; i++) { path_of(p, sizeof p, root, all[i]); mkdir(p, 0755); }
    path_of(run, sizeof run, root, "run/backpack");
    path_of(dji, sizeof dji, root, "run/radio/dji");
    owner_boot_id(boot, sizeof boot);
    air_start(run);
    CHECK(!air_dji_clear(&why) && !air_ground(&why), "Home has said nothing: not known");
    static const struct { const char *said, *why; } v[] = {
        { "linked=0\narmed=0\nlost=0", NULL }, { "linked=1\narmed=0\nlost=0", "DJI drone connected" }, { "linked=1\narmed=1\nlost=0", "DJI drone armed" },
        { "linked=0\narmed=1\nlost=0", "DJI drone armed" }, { "linked=0\narmed=-1\nlost=3\naloft=3", "DJI drone lost while armed" }, { "linked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nowes=1", NULL }, { "linked=-1\narmed=0\nlost=0", "DJI link not known" },
        { "linked=0\narmed=-1\nlost=0", "DJI link not known" }, { "linked=0\narmed=0", "DJI link not known" }, { "", "DJI link not known" } };
    for (size_t i = 0; i < sizeof v / sizeof *v; i++) {
        snprintf(text, sizeof text, "boot=%spid=%d\n%s\nat=%lld\n", boot, (int)getppid(), v[i].said, (long long)tg_dji_now_ms());
        write_text(dji, text);
        why = "";
        CHECK(air_dji_clear(&why) == !v[i].why && (!v[i].why || !strcmp(why, v[i].why)), v[i].said);
        CHECK(air_ground(&why) == !v[i].why, "the driver, too");
    }
    snprintf(text, sizeof text, "boot=an earlier one\npid=%d\n%s\nat=%lld\n", (int)getppid(), v[0].said, (long long)tg_dji_now_ms());
    write_text(dji, text);
    CHECK(!air_dji_clear(&why), "from before a restart: not known");
    snprintf(text, sizeof text, "boot=%spid=%d\n%s\nat=%lld\n", boot, 0x3ffffff, v[0].said, (long long)tg_dji_now_ms());
    write_text(dji, text);
    CHECK(!air_dji_clear(&why), "who said it is gone: not known");
    int unknown = 0;
    CHECK(air_still_clear(&unknown, &why) && !air_still_clear(&unknown, &why) && !air_still_clear(&unknown, &why), "while listening: from the second look");
    /* Home hangs, and its process is still there: slow for 5 s it may be, then nobody knows, also about what is not said any more */
    static const struct { const char *said; int age, clear; const char *why; } old[] = {
        { "linked=0\narmed=0\nlost=0", 7300, 1, "" }, { "linked=0\narmed=0\nlost=0", 11000, 0, "DJI link not known" },
        { "linked=0\narmed=0\nlost=0", -60000, 0, "DJI link not known" }, { "linked=1\narmed=0\nlost=0", 11000, 0, "DJI drone connected" },
        { "linked=1\narmed=1\nlost=0", 11000, 0, "DJI drone armed" } };
    for (size_t i = 0; i < sizeof old / sizeof *old; i++) {
        snprintf(text, sizeof text, "boot=%spid=%d\n%s\nat=%lld\n", boot, (int)getppid(), old[i].said, (long long)tg_dji_now_ms() - old[i].age);
        write_text(dji, text);
        why = "";
        CHECK(air_dji_clear(&why) == old[i].clear && (old[i].clear || !strcmp(why, old[i].why)), "an old word warns, but does not clear");
    }
    snprintf(text, sizeof text, "boot=%spid=%d\n%s\nat=%lld\n", boot, (int)getppid(), v[0].said, (long long)tg_dji_now_ms());
    write_text(dji, text);

    path_of(p, sizeof p, root, "data/analog/flying");
    write_text(p, "1");
    CHECK(air_dji_clear(&why) && !air_ground(&why) && !strcmp(why, "Drone armed"), "a receiver's aircraft is armed: no change, but listening goes on");
    unlink(p);
    path_of(p, sizeof p, root, "data/analog/radio");
    write_text(p, "an earlier start\n");
    CHECK(air_ground(&why), "a mark from before a restart");
    write_text(p, boot);
    CHECK(!air_ground(&why) && !strcmp(why, "Receiver is running"), "one that runs");
    unlink(p);
    path_of(p, sizeof p, root, "run/radio/want");
    snprintf(text, sizeof text, "boot=%ssource=analog\n", boot);
    write_text(p, text);
    CHECK(!air_ground(&why), "one that Home has just asked for");
    snprintf(text, sizeof text, "boot=%ssource=none\n", boot);
    write_text(p, text);
    CHECK(air_ground(&why), "none");
    unlink(p);
}

/* FIPS 180-4's own examples, and lengths around a block's end (sums by sha256sum) */
static void sums(const char *dir) {
    char p[256], text[130];
    path_of(p, sizeof p, dir, "summed");
    static const struct { int n; const char *sum; } v[] = {
        { 0, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855" },
        { 1, "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb" },
        { 55, "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318" },
        { 56, "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a" },
        { 63, "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34" },
        { 64, "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb" },
        { 65, "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0" },
        { 119, "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb" },
        { 120, "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c" },
        { 128, "6836cf13bac400e9105071cd6af47084dfacad4e5e302c94bfed24e013afb73e" },
    };
    for (size_t i = 0; i < sizeof v / sizeof *v; i++) {
        memset(text, 'a', sizeof text);
        text[v[i].n] = 0;
        write_text(p, text);
        CHECK(sum_is(p, v[i].sum), "a file's sum");
        write_text(p, "abc");
        CHECK(!sum_is(p, v[i].sum) && sum_is(p, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"), "another file's");
    }
    unlink(p);
    CHECK(!sum_is(p, v[0].sum), "no file");
}

/* Home's socket, and what comes to it */
static int heard_at_home(int fd, char *got, size_t n) {
    const ssize_t k = recv(fd, got, n - 1, MSG_DONTWAIT);
    got[k > 0 ? k : 0] = 0;
    return (int)k;
}

static uint8_t g_other[RING_FRAME];
static int g_others_seen;
static void other_frame(const uint8_t *f) { g_others_seen++; memcpy(g_other, f, RING_FRAME); }

static void for_home(const char *dir) {
    char run[200], home[220], got[64];
    snprintf(run, sizeof run, "%s/backpack", dir);
    snprintf(home, sizeof home, "%s/home", dir);
    mkdir(run, 0755);
    mkdir(home, 0755);
    struct sockaddr_un at = { .sun_family = AF_UNIX };
    snprintf(at.sun_path, sizeof at.sun_path, "%.90s/drone.sock", home);
    static const uint8_t sender[6] = { 0x24, 9, 9, 9, 9, 9 }, everyone[6] = { 0xff, 0xff, 0xff, 0xff, 0xff, 0xff };
    uint8_t call[29] = "TG", f[RING_FRAME] = { 0 };
    for (int i = 2; i < 29; i++) call[i] = (uint8_t)(i * 7);
    espnow_frame(f, sizeof f, everyone, sender, call, sizeof call);
    home_start(run);
    CHECK(home_frame(f) == 1, "no Home: nothing happens");
    unlink(at.sun_path);
    const int fd = socket(AF_UNIX, SOCK_DGRAM, 0);
    CHECK(fd >= 0 && bind(fd, (struct sockaddr *)&at, sizeof at) == 0, "Home listens");
    CHECK(home_frame(f) == 1 && heard_at_home(fd, got, sizeof got) == 29 && !memcmp(got, call, 29), "the call, unchanged");
    espnow_frame(f, sizeof f, sender, sender, call, sizeof call);
    CHECK(!home_frame(f), "to somebody else: no call");
    espnow_frame(f, sizeof f, everyone, sender, call, 28);
    CHECK(!home_frame(f), "a shorter one is none");
    espnow_frame(f, sizeof f, everyone, sender, (const uint8_t *)"$X<..........................", 29);
    CHECK(!home_frame(f) && heard_at_home(fd, got, sizeof got) < 0, "nor is a Backpack message");

    /* the chip's buffers: others' frames whole, once each, and the radio's own not */
    static const char *const first[] = TG_BACKPACK_RING_FIRST_BUFFERS;
    const uint32_t a = (uint32_t)strtoul(first[0], NULL, 16) + TG_BACKPACK_RING_FRAME_OFFSET;
    static ring_t r;
    memset(mem, 0, sizeof mem);
    CHECK(ring_open(&r, UID_TEST, mem_read, NULL) == 0, "opened");
    r.other = other_frame;
    land(a, sender, 3, call, sizeof call);
    CHECK(drain(&r, 50, UID_TEST, got) == 0 && g_others_seen == 1 && !memcmp(g_other + 39, call, 29), "another sender's, whole and once");
    land(a, UID_TEST, 4, (const uint8_t *)"r", 1);
    CHECK(drain(&r, 50, UID_TEST, got) == 1 && g_others_seen == 1, "the radio's go the other way");

    /* the link, as ExpressLRS 4 says it: every 240 ms, also without an aircraft */
    link_t_ l = { 0 };
    CHECK(link_now(&l, 100000) == LINK_UNKNOWN, "never heard");
    long long t = 100000;
    for (int i = 0; i < 20; i++) link_take(&l, 0, t += 240);
    CHECK(link_now(&l, t) == LINK_OFF, "the radio is on, no aircraft");
    link_take(&l, 99, t += 240);
    CHECK(link_now(&l, t) == LINK_UNKNOWN, "a moment is not yet a link");
    for (int i = 0; i < 13; i++) link_take(&l, i == 5 ? -1 : 99, t += 240);
    CHECK(link_now(&l, t) == LINK_ON && l.number == 1, "on");
    home_link(&l, t);
    CHECK(heard_at_home(fd, got, sizeof got) > 0 && !strcmp(got, "elrs on 1"), "and Home is told");
    CHECK(link_now(&l, t + 1600) == LINK_UNKNOWN, "silence is not off");
    link_take(&l, 99, t += 5000);
    CHECK(l.number == 1 && link_now(&l, t) == LINK_UNKNOWN, "back soon: the same one, looked at anew");
    link_take(&l, 99, t += 11000);
    CHECK(l.number == 2, "back later: another one");

    /* what the aircraft calls itself: with its link, never with the next one */
    link_t_ r3 = { 0 };
    CHECK(!link_craft(&r3, ""), "not said");
    for (int i = 0; i < 14; i++) link_take(&r3, 99, t += 240);
    home_link(&r3, t);
    CHECK(heard_at_home(fd, got, sizeof got) > 0 && heard_at_home(fd, got, sizeof got) < 0, "never said: only the link");
    CHECK(link_craft(&r3, "Kestrel 5") && !link_craft(&r3, "Kestrel 5") && !link_craft(&r3, ""), "news once");
    home_link(&r3, t);
    CHECK(heard_at_home(fd, got, sizeof got) > 0 && !strcmp(got, "elrs on 1"), "the link first");
    CHECK(heard_at_home(fd, got, sizeof got) > 0 && !strcmp(got, "craft Kestrel 5"), "and Home is told the name");
    home_link(&r3, t + 5000);
    CHECK(heard_at_home(fd, got, sizeof got) > 0 && !strcmp(got, "elrs unknown") && heard_at_home(fd, got, sizeof got) < 0, "the link is not known: no name");
    link_take(&r3, 0, t += 240);
    for (int i = 0; i < 14; i++) link_take(&r3, 99, t += 240);
    home_link(&r3, t);
    CHECK(heard_at_home(fd, got, sizeof got) > 0 && heard_at_home(fd, got, sizeof got) < 0, "the aircraft went, and one came: which one is not known");
    link_craft(&r3, "Merlin");
    link_take(&r3, 99, t += 20000);
    CHECK(!*r3.craft, "the same after a silence");
    close(fd);
    unlink(at.sun_path);

    /* the messages themselves */
    msg_stream_t s = { .n = 0 };
    msg_t_ m;
    uint8_t p[40], c[14] = { 0xc8, 12, 0x14, 40, 41, 87 };
    c[13] = crc8_d5(c + 2, 11);
    CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, 14), &m) == 1 && m.kind == MSG_LINK && m.quality == 87, "link statistics");
    c[5] = 0;
    CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, 14), &m) == 1 && m.kind == MSG_OTHER, "a wrong checksum: nothing");
    CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, 9), &m) == 1 && m.kind == MSG_OTHER, "cut off: nothing");

    /* what the flight controller says of arming, in its flight mode */
    static const struct { const char *mode; int arm; } says[] = {
        { "AIR", 1 }, { "AIR*", 0 }, { "ACRO*", 0 }, { "WAIT*", 0 }, { "ANGL!", 0 }, { "ANGL?", 0 }, { "ANGL", 1 }, { "!FS!", -1 }, { "!FS!*", 0 },
        { "OK", 0 }, { "!ERR", 0 }, { "WAIT", 0 }, { "TURT", 1 }, { "", -1 } };
    for (size_t i = 0; i < sizeof says / sizeof *says; i++) {
        uint8_t f[24] = { 0xc8, 0, 0x21 };
        const size_t k = strlen(says[i].mode) + 1;      /* with its end */
        memcpy(f + 3, says[i].mode, k);
        f[1] = (uint8_t)(k + 2);
        f[3 + k] = crc8_d5(f + 2, k + 1);
        CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, f, k + 4), &m) == 1 && m.kind == MSG_LINK && m.quality == -1 && m.arm == says[i].arm, says[i].mode);
    }
    c[5] = 87;
    CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, 14), &m) == 1 && m.kind == MSG_LINK && m.arm == -1, "link statistics say nothing of arming");
    static const struct { uint8_t d[28]; size_t n; const char *is; } names[] = {
        { { 0xea, 0xc8, 0x30, 9, 10, 'K', 'e', 's', 't', 'r', 'e', 'l', ' ', '5' }, 14, "Kestrel 5" },
        { { 0xea, 0xc8, 0x3f, 16, 10, 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p' }, 21, "abcdefghijklmnop" },
        { { 0xea, 0xc8, 0x30, 1, 10, 'A', 0, 0 }, 8, "A" },                    /* more than its size: passed over */
        { { 0xea, 0xc8, 0x30, 0, 10 }, 5, "" }, { { 0xea, 0xc8, 0x30, 3, 10, 'A' }, 6, "" }, { { 0xea, 0xc8, 0x30, 3 }, 4, "" },
        { { 0xea, 0xc8, 0x30, 1, 11, 'A' }, 6, "" }, { { 0xea, 0xc8, 0xb0, 1, 10, 'A' }, 6, "" }, { { 0xea, 0xc8, 0x20, 1, 10, 'A' }, 6, "" },
        { { 0xea, 0xc8, 0x30, 2, 10, 'A', 0x1b }, 7, "" },
        { { 0xea, 0xc8, 0x30, 17, 10, 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q' }, 22, "" },
        { { 0xea, 0xec, 0x30, 1, 10, 'A' }, 6, NULL } };                       /* of the receiver, not of the flight controller */
    for (size_t i = 0; i < sizeof names / sizeof *names; i++) {
        uint8_t c[40] = { 0xc8, (uint8_t)(names[i].n + 2), 0x7b };
        memcpy(c + 3, names[i].d, names[i].n);
        c[3 + names[i].n] = crc8_d5(c + 2, names[i].n + 1);
        const int got_it = feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, names[i].n + 4), &m);
        CHECK(got_it == 1 && m.kind == (names[i].is ? MSG_LINK : MSG_OTHER), "an answer over telemetry");
        CHECK(!names[i].is || (m.quality == -1 && !strcmp(m.craft, names[i].is)), "the craft name in it");
    }
    for (int n = 0; n < 16; n++) {      /* the low digit counts the radio's questions */
        uint8_t c[] = { 0xc8, 8, 0x7b, 0xea, 0xc8, (uint8_t)(0x30 | n), 1, 10, 'A', 0 };
        c[9] = crc8_d5(c + 2, 7);
        CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, sizeof c), &m) == 1 && m.kind == MSG_LINK && !strcmp(m.craft, "A"), "any number of a question");
    }
    for (int c0 = 'A'; c0 <= 'Z'; c0++) {      /* one letter there, two promised: what lies behind it is not a name, letter or not */
        uint8_t c[] = { 0xc8, 8, 0x7b, 0xea, 0xc8, 0x30, 2, 10, (uint8_t)c0, 0 };
        c[9] = crc8_d5(c + 2, 7);
        CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, sizeof c), &m) == 1 && !*m.craft, "a name that is cut off");
    }
    for (int b = 0; b < 256; b++) {
        uint8_t c[] = { 0xc8, 9, 0x7b, 0xea, 0xc8, 0x30, 2, 10, 'A', (uint8_t)b, 0 };
        c[10] = crc8_d5(c + 2, 8);
        CHECK(feed(&s, p, packet(p, MSP_ELRS_CRSF_TLM, c, sizeof c), &m) == 1 && !*m.craft == (b < ' ' || b > '~'), "only what can be printed");
    }
    /* `bench craft Kestrel 5` of our ESP32-S3 program (craft-name/board/esp32/main/bench.c), as it goes into the air */
    static const uint8_t bench[] = { 0x24, 0x58, 0x3c, 0x00, 0x11, 0x00, 0x12, 0x00, 0xc8, 0x10, 0x7b, 0xea, 0xc8, 0x30, 0x09, 0x0a, 'K', 'e', 's', 't', 'r', 'e', 'l', ' ', '5', 0x59, 0xa5 };
    CHECK(feed(&s, bench, sizeof bench, &m) == 1 && m.kind == MSG_LINK && !strcmp(m.craft, "Kestrel 5") && m.arm == -1, "the board's name");
    CHECK(feed(&s, p, packet(p, MSP_RECORDING_STATE, (const uint8_t[]){ 1, 0, 0 }, 3), &m) == 1 && m.kind == MSG_RECORD && m.arm == -1, "nor does the recording switch");
    memset(&l, 0, sizeof l);
    char pace[96];
    CHECK(link_arm(&l, 0, 1000) && !link_arm(&l, 0, 2000) && link_arm(&l, 1, 6000) && l.arms == 3 && l.arm_at == 6000, "another word, and how many");
    CHECK(!link_pace(&l, 60999, pace, sizeof pace), "not each second");
    CHECK(link_pace(&l, 61000, pace, sizeof pace) && strstr(pace, "every 2500 ms, longest gap 4000 ms"), "how far apart they are");
    CHECK(!link_pace(&l, 200000, pace, sizeof pace), "none came since");

    /* a flight controller that never says "disarmed" is not known as armed */
    memset(&l, 0, sizeof l);
    link_take(&l, -1, 1000);
    CHECK(!link_arm(&l, 1, 1000) && !link_arm(&l, 1, 2000) && !l.arms, "armed without the sign before: no word");
    CHECK(link_arm(&l, 0, 3000) && link_arm(&l, 1, 4000) && l.arms == 2 && l.armed, "with it: armed");
    link_take(&l, -1, 5000);
    CHECK(!link_arm(&l, 1, 5000) && l.arms == 3 && l.arm_at == 5000, "and again, within one link");
    link_take(&l, -1, 20000);
    CHECK(!link_arm(&l, 1, 20000) && l.arms == 3 && l.arm_at == 5000, "another link, maybe another drone: not before it has said it, too");
    CHECK(link_arm(&l, 0, 21000) && link_arm(&l, 1, 22000), "then again");
}

/* What the goggles send: SET_PTR as ExpressLRS's head trackers build it (tools/elrs_backpack.py of g3-elrs-headtracker,
 * from Backpack's src/module_base.cpp), the ask for the radio's cached state, and the ESP-NOW frame around them */
static void head_tracking(void) {
    static const struct { float yaw, pitch, roll; uint8_t want[15]; } v[] = {
        { 0, 0, 0, { 0x24, 0x58, 0x3c, 0x00, 0x83, 0x03, 0x06, 0x00, 0xdf, 0x03, 0xdf, 0x03, 0xdf, 0x03, 0x33 } },
        { 10, -5, 0, { 0x24, 0x58, 0x3c, 0x00, 0x83, 0x03, 0x06, 0x00, 0x0b, 0x04, 0xdf, 0x03, 0xf5, 0x03, 0x6c } },
        { -90, 45, -30, { 0x24, 0x58, 0x3c, 0x00, 0x83, 0x03, 0x06, 0x00, 0x4f, 0x02, 0x5a, 0x03, 0x17, 0x03, 0x20 } },
        { 179.5f, -180, 12.25f, { 0x24, 0x58, 0x3c, 0x00, 0x83, 0x03, 0x06, 0x00, 0xfd, 0x06, 0x15, 0x04, 0x00, 0x07, 0x6e } },
        { -0.5f, 0.25f, -0.75f, { 0x24, 0x58, 0x3c, 0x00, 0x83, 0x03, 0x06, 0x00, 0xdd, 0x03, 0xdc, 0x03, 0xde, 0x03, 0x12 } },
    };
    for (size_t i = 0; i < sizeof v / sizeof *v; i++) {
        uint8_t got[16];
        CHECK(ptr_packet(got, v[i].yaw, v[i].pitch, v[i].roll) == 15 && !memcmp(got, v[i].want, 15), "SET_PTR in ExpressLRS's axes (tools/elrs_backpack.py ptr --yaw=-y --pitch=-p)");
    }
    uint8_t a[16], b[16];
    ptr_packet(a, 190, 0, 0);
    ptr_packet(b, -170, 0, 0);                          /* the same turn either way */
    CHECK(!memcmp(a, b, 15), "past half a turn, the other side");
    ptr_packet(a, 20, 5, 0);
    ptr_packet(b, 20.2f, 5, 0);
    CHECK(ptr_still(a, b) && ptr_still(b, a), "a step of noise: still");
    ptr_packet(b, 21, 5, 0);
    CHECK(!ptr_still(a, b), "a degree is a movement");
    ptr_packet(b, 20, 5, -1);
    CHECK(!ptr_still(a, b), "on every axis");
    CHECK(ptr_wrap(-540) == 180 || ptr_wrap(-540) == -180, "wrapped");

    /* the radio's HT switch, as its backpack says it */
    msg_stream_t s = { .n = 0 };
    msg_t_ m;
    uint8_t p[16];
    const uint8_t on = 1, off = 0;
    CHECK(feed(&s, p, packet(p, MSP_ELRS_SET_HEAD_TRACKING, &on, 1), &m) == 1 && m.kind == MSG_HEAD_TRACKING && m.enabled == 1, "HT on");
    CHECK(feed(&s, p, packet(p, MSP_ELRS_SET_HEAD_TRACKING, &off, 1), &m) == 1 && m.kind == MSG_HEAD_TRACKING && m.enabled == 0, "HT off");
    msg_t_ m2 = m;
    m2.enabled = 1;
    CHECK(!msg_same(&m, &m2), "on and off differ");

    /* what we send reads back as sent */
    const uint8_t zero = 0;
    const size_t n = msg_command(p, MSP_ELRS_REQU_VTX_PKT, &zero, 1);
    CHECK(n == 10 && feed(&s, p, n, &m) == 1 && m.function == MSP_ELRS_REQU_VTX_PKT, "the ask for the cached state");

    /* in a frame from the UID to the UID, read back by the receiving side */
    static const uint8_t everyone[6] = { 0xff, 0xff, 0xff, 0xff, 0xff, 0xff };
    uint8_t f[RING_FRAME];
    const size_t len = espnow_frame(f, sizeof f, UID_TEST, UID_TEST, v[1].want, 15);
    const uint8_t *body;
    size_t size;
    CHECK(len == 32 + 7 + 15 && espnow_body(f, len, UID_TEST, &body, &size) && size == 15 && !memcmp(body, v[1].want, 15), "an ESP-NOW frame");
    CHECK(!memcmp(f + 4, UID_TEST, 6), "to the UID: an ESP8285 backpack hears only its peer");
    CHECK(!memcmp(f + 16, UID_TEST, 6), "the BSSID is the UID: cfg80211 lets it out of our AP");
    CHECK(espnow_frame(f, sizeof f, everyone, UID_TEST, v[1].want, 15) == len && !memcmp(f + 4, everyone, 6) && !memcmp(f + 16, UID_TEST, 6),
          "the same to everyone, for a radio that takes nothing else");
    CHECK(espnow_frame(f, 40, everyone, UID_TEST, v[1].want, 15) == 0, "too small a buffer: nothing");
}

/* The channel only when somebody has asked for it */
static void channel_asked(const char *dir) {
    static const struct { const char *text; int want; } v[] = {
        { "", 0 }, { "analog=Custom\n", 0 }, { "analog=Custom\nchannel=0\n", 0 }, { "analog=Custom\nchannel=1\n", 1 }, { "analog=All\n", 1 },
        { "analog=Off\nchannel=1\n", 0 }, { "channel=1\n", 1 } };
    char p[256];
    path_of(p, sizeof p, dir, "asked.conf");
    for (size_t i = 0; i < sizeof v / sizeof *v; i++) {
        write_text(p, v[i].text);
        CHECK(config_channel(p) == v[i].want, v[i].text);
    }
    unlink(p);
}

/* Settings from before the Analog FPV choice: tinkerglass writes only the keys a save names, so "analog" is absent */
static void settings(const char *dir) {
    char path[512];
    snprintf(path, sizeof path, "%s/backpack.conf", dir);
    static const struct { const char *text, *key; int want; } cases[] = {
        { "", "record", 1 },                                            /* nothing set: All */
        { "bind_phrase=x\nrecord=0\nchannel=1\nosd=1\n", "record", 0 }, /* REC was off: it stays off */
        { "bind_phrase=x\nrecord=0\nchannel=1\nosd=1\n", "channel", 1 },
        { "osd=0\n", "osd", 0 },
        { "osd=0\n", "record", 1 },
        { "record=1\nchannel=1\nosd=1\n", "record", 1 },
        { "analog=Off\nrecord=1\n", "record", 0 },
        { "analog=All\nrecord=0\n", "record", 1 },                     /* chosen: the old switch no longer counts */
        { "analog=Custom\nrecord=0\nchannel=1\n", "record", 0 },
        { "analog=Custom\nrecord=0\nchannel=1\n", "channel", 1 },
        { "analog=Custom\n", "osd", 1 },
    };
    for (size_t i = 0; i < sizeof cases / sizeof *cases; i++) {
        FILE *f = fopen(path, "w");
        CHECK(f != NULL, "settings file");
        if (!f) return;
        fputs(cases[i].text, f);
        fclose(f);
        char what[96];
        snprintf(what, sizeof what, "settings case %zu", i);
        CHECK(config_from_radio(path, cases[i].key) == cases[i].want, what);
    }
    char v[16];
    config_get(path, "bind_phrase", "none", v, sizeof v);
    CHECK(!strcmp(v, "none"), "an absent key gives the default");
    unlink(path);
}

/* asks from now on, unanswered: how many go out within an hour, and how many of them to everyone */
static int asks(addr_t *a, long long *t, int *to_all) {
    int n = 0, bc;
    *to_all = 0;
    for (const long long end = *t + 3600000; *t < end; *t += 50)
        if (addr_probe(a, *t, &bc)) { n++; *to_all += bc; }
    return n;
}

/* The way to the radio's backpack: asks at the start and when the way comes to matter, none once one is answered */
static void addressing(const char *dir) {
    addr_t a;
    int bc = -1, to_all;
    long long t = 1000;
    addr_start(&a, 0, t);
    CHECK(addr_probe(&a, t, &bc) == 1 && bc == 0, "the first ask goes to the UID");
    CHECK(addr_probe(&a, t + 100, &bc) == 0, "one ask at a time");
    CHECK(addr_heard(&a, t + 100) == 1 && a.confirmed && !a.broadcast, "answered: to the UID");
    CHECK(addr_heard(&a, t + 200) == 0, "a message nobody asked for says nothing");
    CHECK(asks(&a, &t, &to_all) == 0, "and no ask after an answer, as a VRx");

    addr_kick(&a, t);
    CHECK(addr_probe(&a, t, &bc) == 1 && bc == 0, "the HT switch going on asks again");
    CHECK(addr_heard(&a, t + 10) == 0 && a.confirmed, "still the same way: nothing new");
    CHECK(asks(&a, &t, &to_all) == 0, "and quiet again");

    /* one lost answer does not move a radio that takes both ways away from the UID */
    addr_kick(&a, t);
    addr_probe(&a, t, &bc);
    CHECK(addr_probe(&a, t + TG_BACKPACK_ADDR_WAIT_MS, &bc) == 0 && a.confirmed && !a.broadcast, "unanswered: the way stays");
    CHECK(addr_heard(&a, t + TG_BACKPACK_ADDR_WAIT_MS + 1) == 0, "an answer after the wait is not one");
    t += TG_BACKPACK_ADDR_PROBE_MS;
    CHECK(addr_probe(&a, t, &bc) == 1 && bc == 0, "the UID once more, a second later");
    CHECK(addr_probe(&a, t + TG_BACKPACK_ADDR_PROBE_MS - 1, &bc) == 0, "not sooner");
    t += TG_BACKPACK_ADDR_PROBE_MS;
    CHECK(addr_probe(&a, t, &bc) == 1 && bc == 1 && !a.broadcast, "then everyone, while frames go on to the UID");
    CHECK(addr_heard(&a, t + 10) == 1 && a.confirmed && a.broadcast, "answered: to everyone from now");

    addr_kick(&a, t + 20);
    CHECK(addr_probe(&a, t + 20, &bc) == 0 && addr_heard(&a, t + 20) == 0 && a.broadcast, "a second message of that answer is not the next one's");
    t += TG_BACKPACK_ADDR_WAIT_MS;
    CHECK(addr_probe(&a, t, &bc) == 1 && bc == 0 && a.broadcast, "next time the UID is asked first again");
    CHECK(addr_heard(&a, t + 30) == 1 && !a.broadcast, "and taken back once it answers");

    addr_start(&a, 1, t);
    CHECK(asks(&a, &t, &to_all) > 300 && t > 3600000 && to_all > 100, "never heard: asked on, both ways");
    CHECK(addr_heard(&a, t + 2000) == 0 && asks(&a, &t, &to_all) <= 1, "heard: no more");
    addr_kick(&a, t);
    CHECK(asks(&a, &t, &to_all) == TG_BACKPACK_ADDR_PROBES && to_all == TG_BACKPACK_ADDR_PROBES / 3, "heard once: so many asks, then it waits, as a VRx does");
    CHECK(a.broadcast && !a.confirmed, "in the way remembered");
    addr_kick(&a, t);
    CHECK(addr_probe(&a, t, &bc) == 1, "the HT switch going on asks at once");
    addr_kick(&a, t + 10);
    CHECK(addr_probe(&a, t + 11, &bc) == 0, "never two asks at a time");

    char path[300];
    snprintf(path, sizeof path, "%s/addressing", dir);
    const uint8_t uid[6] = { 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc }, other[6] = { 2, 0, 0, 0, 0, 1 };
    CHECK(addr_load(path, uid) == -1, "nothing remembered");
    CHECK(addr_save(path, uid, 1) == 0 && addr_load(path, uid) == 1, "everyone, remembered");
    CHECK(addr_save(path, uid, 0) == 0 && addr_load(path, uid) == 0, "the UID, remembered");
    CHECK(addr_load(path, other) == -1, "another radio's is not ours");
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    parsing();
    espnow();
    acting(argv[1]);
    damaged(argv[1]);
    radio_rec();
    osd_messages(argv[1]);
    sharing(argv[1]);
    patching(argv[1]);
    patching_in_pieces(argv[1]);
    for_home(argv[1]);
    in_the_air(argv[1]);
    sums(argv[1]);
    channel_asked(argv[1]);
    ringing();
    head_tracking();
    addressing(argv[1]);
    settings(argv[1]);
    return failed;
}
