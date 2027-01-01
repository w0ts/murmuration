/*
 * fpvos_place_armed_test.c: the receiver itself (join_place() in service/fpvos_join.c) tells an air unit to go to another channel only while its
 * flight controller says that it is disarmed. Armed, not known, a word that is too old, the first seconds of a link: nothing is sent. And it is
 * asked again right before the modem gets the order. After that nobody can take it back, and both end on one channel whatever of it arrives. The
 * real receiver, with this test's clock, flight controller and air unit. Linux only.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define clock_gettime t_clock
#define fpvos_rx_osd  t_osd
#include "../service/fpvos_join.c" /* first: it says itself which functions of the system it wants */

#include "power/word.h"

#undef NDEBUG
#include <assert.h>
#include <sys/stat.h>

volatile sig_atomic_t g_stop;
const char *fpvos_run_root(void) { return "."; }
uint8_t *fpvos_load_ap_image(size_t *n) { *n = 0; return NULL; }
uint8_t *fpvos_load_l1c_image(size_t *n) { *n = 0; return NULL; }
uint8_t *fpvos_load_cp_image(size_t *n) { *n = 0; return NULL; }
int fpvos_asset_dir(const char *probe, char *out, size_t cap) { (void)probe; (void)out; (void)cap; return -1; }
int fpvos_dsp_image_load(void) { return -1; }
int fpvos_burst_image_load(int m) { (void)m; return -1; }

#define HERE  15 /* 5839 MHz */
#define THERE 25 /* 5805 MHz */
#define MS    1000u
static uint64_t g_now;
int t_clock(clockid_t id, struct timespec *t) {
    (void)id;
    t->tv_sec = (time_t)(g_now / 1000000u), t->tv_nsec = (long)(g_now % 1000000u) * 1000;
    return 0;
}
static ar8030_osd_parser g_osd;
const ar8030_osd_parser *t_osd(const fpvos_rx *rx) { (void)rx; return &g_osd; }

static join_ctx C;
static int g_bad, g_held;
enum { DISARMED, ARMED, SILENT };

/* The flight controller's answer to MSP_STATUS in a packet of the air unit, as in fpvos_fc_said_test.c */
static void says(int armed) {
    uint8_t m[7 + 6 + 64 + 5] = { 0xfe, 0xa5, 0, 0, 0, 0, 2, '$', 'M', '>' };
    const uint8_t n = 11, func = 101;
    m[4] = (uint8_t)((7u + n) << 4), m[5] = (uint8_t)((7u + n) >> 4);
    m[10] = n, m[11] = func, m[12 + 6] = (uint8_t)armed;
    uint8_t sum = n ^ func;
    for (int i = 0; i < n; i++) sum ^= m[12 + i];
    m[12 + n] = sum;
    pthread_mutex_lock(&C.rx_mu); /* as the thread that reads the radio */
    join_on_osd_bytes(m, 18u + n, &C);
    pthread_mutex_unlock(&C.rx_mu);
}

/* ---- The air unit, and the modem on our side ----
 * All replies with one command are one order to the modem (join_say_next()), which sends them by itself, one a burst: from then on nobody can stop
 * it. The air unit takes the command with the first one that it hears, says for 16 bursts where it goes, and goes. The modem goes along once two of
 * those agree; if not, it looks for it. That is dsp/m7/ap_fpvos.c with fpvos_hop.h, played here with the same functions */
#define BURST_US 5634u
static struct {
    int hears, reads;  /* how many of the replies, and of the 16 announcements, arrive */
    int channel, to;   /* the air unit's; where it was told to go, 0: nowhere */
    uint64_t goes;     /* when */
    int apart_ms, moves;
} A;

static int khz_channel(uint32_t khz) { return (int)fpvos_hop_channel(khz / 1000u); }

/* The air unit has gone from `was` to `to`, and the modem has not seen it: ms until both are on one channel for long enough to be found. It
 * goes back when it has heard nothing for 2 s. The modem first gives up a wide link, 0.5 s */
static int found_after(int was, int to, int before, int wide) {
    fpvos_hop_search s;
    const uint32_t home = (uint32_t)fpvos_ch_mhz(was), away = (uint32_t)fpvos_ch_mhz(to), last = before ? (uint32_t)fpvos_ch_mhz(before) : 0u;
    uint32_t at = home;
    const int from = wide ? 500 : 0;
    fpvos_hop_search_at(&s, home, (uint32_t)from + 1u);
    for (int ms = from, same = 0; ms < 20000; ms++) {
        const uint32_t next = ms > from ? fpvos_hop_search_next(&s, FPVOS_HOP_ALL, last, (uint32_t)ms) : 0u;
        if (next) at = next, same = 0;
        const uint32_t air = ms < 2000 ? away : home;
        same = at == air ? same + 1 : 0;
        if (same >= 100) return ms; /* the search takes some 20 ms and a few bursts */
    }
    return -1;
}

static void air_step(void) {
    if (!A.to || g_now < A.goes) return;
    fpvos_hop_told told = { 0, 0 };
    int follows = 0;
    for (int i = 0; i < A.reads; i++) follows |= fpvos_hop_agrees(&told, (uint32_t)fpvos_ch_mhz(A.to), 7u, 0u, 1000u);
    if (follows) A.channel = A.to;
    else A.apart_ms = found_after(A.channel, A.to, 0, 0); /* and it is back where it was by then, or not: see main() */
    C.on_air = (uint8_t)A.channel; /* the telemetry's */
    A.to = 0;
    A.moves++;
}

/* The next order to the modem, if there is one. The command it carries: AR8030_CMD_CHAN_LIST, AR8030_CMD_MOVE, 0: neither */
static int order(void) {
    const unsigned left = C.link.set_left;
    pthread_mutex_lock(&C.s_mu);
    const int is = join_say_next(&C, g_now);
    pthread_mutex_unlock(&C.s_mu);
    if (!is || C.link.set_left >= left || C.say_kind != FPVOS_SAY_COMMAND) return 0;
    assert(C.say_count == FPVOS_LINK_REPEAT && !C.link.set_left);
    if (C.link.set_cmd == AR8030_CMD_MOVE && A.hears) {
        const uint8_t *f = C.link.set;
        A.to = khz_channel((uint32_t)f[2] | (uint32_t)f[3] << 8 | (uint32_t)f[4] << 16);
        A.goes = g_now + 500000u + 16u * BURST_US;
    }
    return C.link.set_cmd;
}

/* `ms` of a link: the flight controller ten times a second, the look for the channel once, an order every 10 ms if `orders`. Those to move */
static int run(int ms, int fc, int orders) {
    int sent = 0;
    for (int i = 0; i < ms; i += 10) {
        g_now += 10 * MS;
        g_osd.air.count++;
        if (g_now / MS % 100 == 0 && fc != SILENT) says(fc == ARMED);
        if (g_now / MS % 1000 == 0) join_place(&C, 1);
        if (orders && order()) sent++;
        air_step();
    }
    return sent;
}

static void choose(int channel) {
    char text[32];
    fpvos_ch_text(channel, text, sizeof text);
    FILE *f = fopen(TG_FPVOS_CONF_FILE, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

/* A link that has just begun, on HERE */
static void link_new(int chosen) {
    static const uint8_t air[4] = { 1, 2, 3, 4 };
    pthread_mutex_destroy(&C.rx_mu), pthread_mutex_destroy(&C.s_mu);
    memset(&C, 0, sizeof C);
    pthread_mutex_init(&C.rx_mu, NULL), pthread_mutex_init(&C.s_mu, NULL);
    C.data = ".";
    C.session = C.live_tx = C.width_seek = 1;
    C.track = S2_FIQ_TRACK_REPLIES;
    C.rx = (fpvos_rx *)(void *)&g_osd; /* only t_osd() is given it */
    C.channel = C.link.channel = HERE;
    C.link.have_air = 1;
    memcpy(C.link.air, air, sizeof air);
    C.link.links = 1;
    C.say_step = SAY_NEWS;
    C.say_key = -1;
    C.on_air = HERE;
    memset(&A, 0, sizeof A);
    A.hears = 8, A.reads = 16, A.channel = HERE;
    fpvos_fc_said_new(&C.fc);
    memset(&g_osd, 0, sizeof g_osd);
    g_osd.air.low_power = g_osd.air.low_setting = -1;
    g_osd.air.temp_c = AR8030_NO_TEMP;
    g_now = (g_now / 1000000u + 100u) * 1000000u;
    choose(chosen);
}

static void is(const char *what, int ok) {
    printf("%-5s %s\n", ok ? "ok" : "RED", what);
    g_bad += !ok;
}

static void nothing(const char *what, int fc) {
    link_new(THERE);
    is(what, run(12000, fc, 1) == 0 && !C.link.set_left);
}

/* What waits goes to the modem: the flight controller speaks once more after it was asked for */
static void all_sent(void) {
    for (int i = 0; i < 100 && C.link.set_left; i++) {
        g_now += 10 * MS;
        says(0);
        (void)order();
    }
    assert(!C.link.set_left);
}

/* Until an order of this kind waits for the modem */
static void until(int cmd) {
    for (int i = 0; i < 12000 && !(C.link.set_left && C.link.set_cmd == cmd); i += 10) {
        if (C.link.set_left && C.link.set_cmd != cmd) all_sent();
        (void)run(10, DISARMED, 0);
    }
    assert(C.link.set_left == FPVOS_LINK_REPEAT && C.link.set_cmd == cmd);
}

/* It arms while the order waits: the modem never gets it. Disarmed again, it is told anew */
static void arms_waiting(const char *what, int cmd) {
    char text[120];
    link_new(THERE);
    until(cmd);
    says(1);
    snprintf(text, sizeof text, "it arms while %s waits: not sent, the link stays", what);
    is(text, run(12000, ARMED, 1) == 0 && !C.link.set_left && !A.moves && C.channel == HERE);
    snprintf(text, sizeof text, "and disarmed again it is told anew, and goes (%s)", what);
    is(text, run(12000, DISARMED, 1) == 2 && C.channel == THERE && A.channel == THERE);
}

/* It arms once the modem has the order: `hears` of the 8 replies reach the air unit. Both are on the same channel afterwards, whichever it is */
static void arms_after(int hears) {
    char text[120];
    link_new(THERE);
    A.hears = hears;
    until(AR8030_CMD_MOVE);
    all_sent();
    says(1);
    const int more = run(12000, ARMED, 1);
    snprintf(text, sizeof text, "it arms after the order, %d of 8 heard: on one channel, nothing further sent", hears);
    is(text, more == 0 && C.channel == A.channel && C.link.channel == A.channel && A.channel == (hears ? THERE : HERE) && !A.apart_ms);
}

/* Eight other replies are with the modem when the move is to go: it does not queue behind them, where nobody could stop it. `arms`: meanwhile */
static void waits_behind(int arms) {
    const uint8_t on = 1;
    link_new(THERE);
    until(AR8030_CMD_MOVE);
    const fpvos_link move = C.link;
    fpvos_link_ask_set(&C.link, AR8030_CMD_STANDBY, &on, 1u);
    assert(order() == AR8030_CMD_STANDBY);
    C.link = move;
    const uint64_t t0 = g_now;
    int went = 0;
    for (int i = 0; i < 100 && !went; i++) {
        g_now += MS;
        if (i == 20) says(arms);
        went = order();
        if (!went && !C.link.set_left) break; /* dropped */
    }
    const int ms = (int)((g_now - t0) / MS);
    char text[120];
    snprintf(text, sizeof text, "other replies are still to be said, %s (%d ms)", arms ? "and it arms: the move is dropped" : "the move waits for them", ms);
    is(text, arms ? !went && !C.link.set_left && ms == 21 : went == AR8030_CMD_MOVE && ms >= 45 && ms <= 47);
}

/* The receiver begins the link anew, and counts its links from 0 again: nothing of the last one counts for it */
static void link_anew(void) {
    static join_ctx fresh;
    static const uint8_t ground[4] = { 5, 6, 7, 8 }, air[4] = { 1, 2, 3, 4 };
    link_new(HERE);
    says(0);
    (void)join_disarmed(&C, &C.armed_seen, 1u), (void)join_disarmed(&C, &C.width_seen, 1u);
    g_now += 4000 * MS;
    says(0);
    g_osd.air.count++;
    is("the link is 4 s old, and disarmed", join_disarmed(&C, &C.armed_seen, 1u) && join_disarmed(&C, &C.width_seen, 1u));
    C.place_on = HERE, C.place_links = 1u, C.width_free = 1;
    join_link_new(&C, &fresh, ground, air);
    is("it begins anew: it is not known to be disarmed, nor where it is settled",
       !join_disarmed(&C, &C.armed_seen, 1u) && !join_disarmed(&C, &C.width_seen, 1u) && !C.width_free && !C.place_on);
}

/* The bandwidth as the session has it, and what the link is on. Whether the receiver ends for it: to or from 10 MHz another program is needed */
static int width_ends(int set, int most, int width, int linked, int fc) {
    link_new(HERE);
    rv_word(&C, 0x01020304u, 25, set);
    C.region = fpvos_region_of("US");
    C.ui_linked = linked;
    fpvos_width_init(&C.widths, most, 0);
    C.width = width;
    g_stop = 0;
    for (int i = 0; i < 80 && !g_stop; i++) {
        g_now += 100 * MS;
        g_osd.air.count++;
        if (fc != SILENT) says(fc == ARMED);
        if (i % 10 == 9) join_width_setting(&C);
    }
    const int ends = g_stop && C.end == FPVOS_END_SETTING;
    g_held = C.width_held;
    g_stop = 0;
    return ends;
}

static void widths(void) {
    static const struct { int set, most, width; } k[] = { { 10, 20, 20 }, { 5, 10, 10 }, { 40, 10, 10 } };
    char text[120];
    for (int i = 0; i < 3; i++) {
        snprintf(text, sizeof text, "bandwidth from %d MHz to %d: only once it is disarmed", k[i].width, k[i].set);
        is(text, !width_ends(k[i].set, k[i].most, k[i].width, 1, ARMED) && !width_ends(k[i].set, k[i].most, k[i].width, 1, SILENT) &&
                 width_ends(k[i].set, k[i].most, k[i].width, 1, DISARMED));
    }
    /* no link: it may be the aircraft that was just lost (fpvos_pair_may()) */
    is("no link, the last one may be flying: not", !width_ends(10, 20, 20, 0, SILENT) && g_held);
    link_new(HERE);
    fpvos_width_init(&C.widths, 20, 0);
    C.width = 20, C.region = fpvos_region_of("US");
    C.pair_may = 1;
    rv_word(&C, 0x01020304u, 25, 10);
    join_width_setting(&C);
    is("no link, and none that may be flying: at once", g_stop && C.end == FPVOS_END_SETTING);
    g_stop = 0;

    /* On 5805 MHz with 40, and 5839 is chosen, where only 20 fits into the band */
    link_new(THERE);
    rv_word(&C, 0x01020304u, 25, 40);
    C.channel = C.link.channel = C.on_air = A.channel = THERE;
    C.region = fpvos_region_of("US");
    C.ui_linked = 1;
    fpvos_width_init(&C.widths, 40, 0);
    C.width = 40;
    choose(THERE);
    for (int i = 0; i < 200 && !C.place_on; i++) { /* the link settles there, disarmed */
        g_now += 100 * MS, g_osd.air.count++, says(0);
        (void)order(), air_step();
        if (i % 10 == 9) join_width_setting(&C), join_place(&C, 1);
    }
    assert(C.place_on == THERE);
    says(1), join_width_setting(&C);
    const int before = C.widths.most;
    choose(HERE);
    for (int i = 0; i < 50; i++) {
        g_now += 100 * MS, says(1);
        if (i % 10 == 9) join_width_setting(&C), join_place(&C, 1);
    }
    snprintf(text, sizeof text, "armed, another channel is chosen: neither the channel nor the width changes (%d, %d MHz)", before, C.widths.most);
    is(text, before == 40 && C.widths.most == 40 && C.channel == THERE);
    for (int i = 0; i < 50; i++) {
        g_now += 100 * MS, g_osd.air.count++, says(0);
        if (i % 10 == 9) join_width_setting(&C);
    }
    snprintf(text, sizeof text, "disarmed: first the width (%d MHz)", C.widths.most);
    is(text, C.widths.most == 20);
    for (int i = 0; i < 100 && !C.link.set_left; i++) {
        g_now += 100 * MS, g_osd.air.count++, says(0);
        if (i % 10 == 9) C.width = C.widths.most, join_width_setting(&C), join_place(&C, 1);
    }
    says(1), join_width_setting(&C);
    snprintf(text, sizeof text, "the air unit is being told, and it arms: it may go there, the width stays (%d MHz)", C.widths.most);
    is(text, C.link.set_cmd == AR8030_CMD_CHAN_LIST && C.widths.most == 20);

    /* Settled on 5805 again with 40, armed, 5839 chosen; the link is lost and comes back: nobody knows what this air unit does next */
    C.link.set_left = 0u;
    C.place.begun = 1, C.place.step = C.place.failed = 0, C.place.chosen = THERE, C.place.links = C.link.links;
    says(1), join_width_setting(&C);
    const int same = C.widths.most;
    C.link.links++;
    says(1), join_width_setting(&C);
    snprintf(text, sizeof text, "armed, another channel is chosen, and another link begins: as wide as fits everywhere (%d, %d MHz)", same, C.widths.most);
    is(text, same == 40 && C.widths.most == 20);
}

/* What the menu's row says while the channel stays, and that it says nothing once it does not */
static int row_says(int why, int held) {
    fpvos_ui_link l;
    static join_figures f;
    C.ui_linked = 1;
    join_sample(&C, &f, &l);
    return l.fc_why == why && l.channel_held == held;
}
static void reasons(void) {
    link_new(THERE);
    (void)run(12000, ARMED, 1);
    C.fc.listed = 1u;
    is("armed: the row has the reason", row_says(FPVOS_FC_ARMED, 1));
    choose(HERE);
    (void)run(1000, ARMED, 1);
    is("and none once the channel in use is chosen", row_says(FPVOS_FC_ARMED, 0));
    link_new(THERE);
    (void)run(12000, SILENT, 1);
    is("the flight controller says nothing: the row has it", row_says(FPVOS_FC_SILENT, 1));
    link_new(THERE);
    (void)run(12000, ARMED, 1); /* a flag, and never a mode list: ANGLE may stand there */
    is("a mode is on, and there was no mode list: the row has it", row_says(FPVOS_FC_NO_LIST, 1));
    C.fc.listed = 1u, C.fc.next = 1;
    is("one mode list alone, with ARM elsewhere: the row has it", row_says(FPVOS_FC_LIST_ONCE, 1));
    link_new(THERE);
    (void)run(12000, DISARMED, 1);
    is("disarmed: it went, and the row says nothing", C.channel == THERE && row_says(FPVOS_FC_DISARMED, 0));
    link_new(THERE);
    (void)run(1000, DISARMED, 1);
    is("disarmed for 1 s: it stays, and the row does not say \"armed\"", C.channel != THERE && row_says(FPVOS_FC_DISARMED, 1));
    link_new(THERE);
    C.fc.listed = 1u, C.fc.arm = C.fc.next = -1;
    (void)run(12000, SILENT, 1);
    is("a mode list without ARM: the row has it", row_says(FPVOS_FC_NO_ARM, 1));
}

/* `ms` of a link at MCS 8 and 5 MHz that takes `passes` (1/100 a pair), with a picture or without. The bars at the end */
static int signal_is(fpvos_rx_stats *s, int ms, int passes, int picture) {
    int bars = -1;
    for (int t = 50; t <= ms; t += 50) {
        g_now += 50 * MS;
        const int n = 18, r = fpvos_rate_index(8);
        s->coded_blocks[k_fpvos_rate[r].stat] += (uint64_t)n;
        s->halves += (uint64_t)n;
        s->passes += (uint64_t)n * fpvos_width_pairs2(5, 8) / 2u * (uint64_t)passes / 100u;
        if (picture) C.last_video_us = g_now;
        join_bars(&C, g_now, s);
        if (t % 1000 == 0) bars = join_quality(&C, g_now, 100);
    }
    return bars;
}
static int shown(void) {
    join_figures f = { 0 };
    fpvos_ui_link l;
    fpvos_hud_in in = { 0 };
    join_sample(&C, &f, &l);
    join_hud(&in, &C);
    is("both HUDs have the same", in.quality == l.quality);
    return l.quality;
}

/* A pilot turns back by the bars: they fall while nothing is lost yet, and are never full without a picture */
static void bars(void) {
    static join_ctx fresh;
    static const uint8_t ground[4] = { 5, 6, 7, 8 }, air[4] = { 1, 2, 3, 4 };
    fpvos_rx_stats s;
    memset(&s, 0, sizeof s);
    link_new(HERE);
    C.rate.automatic = 1;
    fpvos_bars_init(&C.bars);
    is("a strong signal: all four", signal_is(&s, 9000, 10, 1) == 4 && shown() == 100);
    is("no half burst fails, but each takes much correction: fewer, within 2 s", signal_is(&s, 2000, 600, 1) < 4 && shown() < 100);
    is("strong again: not at once", signal_is(&s, 1000, 10, 1) < 4 && signal_is(&s, 14000, 10, 1) == 4);
    is("the picture stops, the link does not: none", signal_is(&s, 3000, 10, 0) == 0 && shown() == 0);
    is("and it is back", signal_is(&s, 1000, 10, 1) == 4 && shown() == 100);
    C.ui_linked = 1;
    join_link_new(&C, &fresh, ground, air);
    is("just after a loss: none", shown() == 0);
    C.last_video_us = g_now;
    is("the first picture, nothing measured yet: neither full nor a warning", shown() > 55 && shown() < 85);
    /* blocks are lost: at once, however short ago the last change was */
    link_new(HERE);
    fpvos_bars_init(&C.bars);
    C.last_video_us = g_now;
    C.level = 4, C.level_us = g_now;
    is("a fifth of the blocks is lost: one bar at once", join_quality(&C, g_now, 20) <= 1 && shown() <= 20);
}

int main(void) {
    char dir[] = "/tmp/fpvos_place_XXXXXX";
    assert(mkdtemp(dir) && chdir(dir) == 0);
    link_new(THERE);
    is("disarmed: it is told, once, and both go", run(12000, DISARMED, 1) == 2 && C.channel == THERE && A.channel == THERE);
    nothing("armed: nothing", ARMED);
    nothing("the flight controller says nothing: nothing", SILENT);
    link_new(THERE);
    is("disarmed, but the link is younger than 3 s: nothing", run(2900, DISARMED, 1) == 0);

    link_new(HERE);
    (void)run(12000, DISARMED, 1);
    choose(THERE);
    g_now += FPVOS_DISARMED_OLD_US;
    is("\"disarmed\" was said 3 s ago: nothing", run(12000, SILENT, 1) == 0);
    is("and said again: it is told", run(12000, DISARMED, 1) > 0);

    link_new(FPVOS_CH_HOP);
    is("armed, AUTO HOP: nothing", run(12000, ARMED, 1) == 0);

    /* Between the question (the list) and the move */
    link_new(THERE);
    until(AR8030_CMD_CHAN_LIST);
    all_sent();
    is("it arms after the list has gone: no move", run(12000, ARMED, 1) == 0);
    link_new(THERE);
    until(AR8030_CMD_CHAN_LIST);
    all_sent();
    g_now += FPVOS_DISARMED_OLD_US;
    is("its word ends after the list has gone: no move", run(12000, SILENT, 1) == 0);

    arms_waiting("the list", AR8030_CMD_CHAN_LIST);
    arms_waiting("the move", AR8030_CMD_MOVE);
    link_new(THERE);
    until(AR8030_CMD_MOVE);
    is("no word since it was asked for: it waits", order() == 0 && C.link.set_left);
    g_now += 400 * MS;
    is("nor 0.4 s later", order() == 0 && C.link.set_left);
    says(0);
    g_now += 299 * MS;
    is("and with a new one it goes", order() == AR8030_CMD_MOVE);
    link_new(THERE);
    until(AR8030_CMD_MOVE);
    g_now += 10 * MS;
    says(0);
    g_now += 300 * MS;
    is("a new one that is 0.3 s old by then: it waits", order() == 0 && C.link.set_left);
    for (int every = 100; every <= 1000; every += 300) {
        char text[80];
        int went = 0;
        for (int phase = 0; phase < 20; phase++) {
            link_new(THERE);
            for (int ms = 0; ms < 12000; ms += 10) {
                g_now += 10 * MS;
                if ((ms + phase * every / 20 / 10 * 10) % every == 0) says(0);
                if (ms % 100 == 0) g_osd.air.count++;
                if (ms % 1000 == 0) join_place(&C, 1);
                (void)order(), air_step();
            }
            went += C.channel == THERE;
        }
        snprintf(text, sizeof text, "a word every %d ms: %d of 20 go within 12 s", every, went);
        is(text, went == 20);
    }
    link_new(THERE);
    until(AR8030_CMD_CHAN_LIST);
    g_now += FPVOS_DISARMED_OLD_US;
    is("no word for 3 s: a list that waits is dropped", order() == 0 && !C.link.set_left);
    says(0);
    int first = 0;
    for (int i = 0; i < 12000 && !first; i += 10) {
        (void)run(10, DISARMED, 0);
        first = C.link.set_left ? C.link.set_cmd : 0;
    }
    is("and it comes again before the move", first == AR8030_CMD_CHAN_LIST);
    waits_behind(0), waits_behind(1);
    arms_after(0), arms_after(1), arms_after(8);

    /* The move is not seen, all 16 announcements lost: how long both are apart at most */
    int most = 0, wide = 0;
    for (int f = 0; f < FPVOS_NCH; f++) for (int t = 0; t < FPVOS_NCH; t++) for (int w = -1; w < FPVOS_NCH; w++) {
        if (f == t) continue;
        const int was = w < 0 ? 0 : FPVOS_CH[w].index, n = found_after(FPVOS_CH[f].index, FPVOS_CH[t].index, was, 0), m = found_after(FPVOS_CH[f].index, FPVOS_CH[t].index, was, 1);
        if (n < 0 || m < 0) most = wide = 99999;
        if (n > most) most = n;
        if (m > wide) wide = m;
    }
    printf("      not seen to go: found again after %d ms at most from 5 MHz, %d ms from a wide link\n", most, wide);
    is("sooner than the receiver gives the link up", most < (int)(JOIN_LOST_US / 1000u) && wide < (int)(JOIN_LOST_US / 1000u));

    widths();
    reasons();
    link_anew();
    bars();

    /* Another order is not touched: arming is no reason to forget it */
    link_new(HERE);
    const uint8_t on = 1;
    fpvos_link_ask_set(&C.link, AR8030_CMD_STANDBY, &on, 1u);
    says(1);
    is("another order still goes when it arms", order() == AR8030_CMD_STANDBY);

    (void)unlink(TG_FPVOS_CONF_FILE);
    assert(chdir("/") == 0 && rmdir(dir) == 0);
    printf("fpvos_place_armed_test: %d red\n", g_bad);
    return g_bad != 0;
}
