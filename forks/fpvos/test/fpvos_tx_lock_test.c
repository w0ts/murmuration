/*
 * fpvos_tx_lock_test.c: as delivered (include/fpvos_tx_lock.h) nothing is transmitted, whoever asks and however. Built five times, each time but the last around
 * another test's stand-ins for the hardware and never with a -DFPVOS_TX_LOCKED:
 *   -DLOCK_CORE     the radio core's own transmit code: not one burst, and no power for any request (Linux)
 *   -DLOCK_JOIN     join --live-tx: the radio is not even loaded
 *   -DLOCK_TXCAL    tx-cal --live-tx: the same
 *   -DLOCK_SESSION  a session, pairing too: no receiver is started
 *   -DLOCK_ARGS     and if one were: it is not told to transmit. The session's own source, with a stand-in for the program it starts
 * With the lock open it does not compile. That is right: the bench package of part B is the only one that may be open.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#if defined(LOCK_ARGS)
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <unistd.h>
static int caught(const char *path, char *const *argv);
#define execv caught
#include "../service/fpvos_session.c"
#undef execv
volatile sig_atomic_t g_stop;
#endif

#define main other_main
#if defined(LOCK_CORE)
#include "fpvos_heat_tx_test.c"
#elif defined(LOCK_JOIN)
#include "fpvos_join_heat_test.c"
#elif defined(LOCK_TXCAL)
#include "fpvos_txcal_heat_test.c"
#elif defined(LOCK_SESSION)
#include "fpvos_supervisor_test.c"
#endif
#undef main

#include "fpvos_tx_lock.h"
_Static_assert(FPVOS_TX_LOCKED == 1, "the transmitter's lock is open: only for part B of the heat bench, or after it has passed");

#if defined(LOCK_CORE)
/* Every antenna, power, table and cap, cool and with all calibration there: refused */
static uint32_t allowed(void) {
    uint32_t n = 0u;
    struct fpvos_tx_temps cool;
    fpvos_tx_temps_eval(40, 40, 400, &cool);
    tables();
    for (int level = -20; level <= 62; level += 2) {
        memset((void *)(uintptr_t)FPVOS_TX_PWR_TABLE_ADDR, level, 8192u);
        for (uint32_t mhz = 5470u; mhz <= 5924u; mhz += 6u) for (uint32_t ant = 0u; ant < 4u; ant++) for (uint32_t two = 0u; two < 2u; two++)
            for (int req = -20; req <= 62; req += 41) {
                const struct fpvos_tx_pwr_query q = { .freq_khz = mhz * 1000u, .ant_idx = (uint8_t)ant, .mimo_2tx = (uint8_t)two, .req_pwr_hdb = (int8_t)req };
                struct fpvos_tx_pwr_solution s;
                fpvos_tx_pwr_solve(&q, (const uint8_t *)(uintptr_t)FPVOS_TX_PWR_TABLE_ADDR, (const uint8_t *)(uintptr_t)FPVOS_TX_RF_NVRAM_ADDR,
                                   (const uint8_t *)(uintptr_t)FPVOS_TX_AMT_TABLE_ADDR, 7u, 62, &cool, &s);
                n += s.reject_mask == 0u;
            }
    }
    return n;
}

int main(void) {
    static const struct { uint32_t at, len; } k_shm[2] = { { 0x73000000u, 0x10000u }, { 0x733f8000u, 0x1000u } };
    (void)other_main;
    for (uint32_t i = 0u; i < 2u; i++) {
        void *want = (void *)(uintptr_t)k_shm[i].at;
        if (mmap(want, k_shm[i].len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0) != want) { perror("mmap"); return 1; }
    }
    boot("locked: a session, cool and all in order");
    live(50, 50, 500);
    (void)run(500u);
    session();
    CHECK(run(20000u) == 0u);
    for (uint32_t with = 0u; with < 2u; with++) { /* tx-cal's single program */
        boot("locked: a single program");
        live(50, 50, 500);
        (void)run(500u);
        ask_power();
        schedule(0u);
        SCHED->enable = 0u;
        CMD->txdfe_en = with;
        ((volatile uint32_t *)(uintptr_t)L1C_TXDFE_DESC_ADDR)[1] = 1u << 14;
        CMD->arm_magic = L1C_RFC_ARM_MAGIC;
        CHECK(run(200u) == 0u && CMD->arm_magic == 0u);
    }
    boot("locked: every power");
    CHECK(allowed() == 0u);
    boot("locked: listening goes on");
    test_dry_run();
    if (!fails) puts("fpvos_tx_lock_test: core ok");
    return fails != 0;
}
#elif defined(LOCK_JOIN) || defined(LOCK_TXCAL)
int main(void) {
    char dir[] = "/tmp/fpvos_tx_lock_XXXXXX";
    (void)other_main;
    assert(mkdtemp(dir) && chdir(dir) == 0 && !mkdir("soc", 0755) && !mkdir("run", 0755) && !mkdir("run/fpvos", 0755) && !mkdir("assets", 0755));
    put("soc/start", "1\n");
    put("soc/temp3", "40000\n");
    assert(!setenv("TG_DATA_DIR", dir, 1));
#if defined(LOCK_JOIN)
    char *av[] = { (char *)"x", (char *)"join", (char *)"--session", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--region=fcc", (char *)"--no-tx-cal",
                   (char *)"--free-run", (char *)"--seconds=1", (char *)"--tx-power=0", NULL };
    F.on = 1;
    R.flags = 1u;
    for (int n = 5; n <= 10; n++) assert(cmd_join(n, av) != 0 && !R.loads && !R.pwr_inits && !R.pwr_sets && !R.sends);
    for (int linked = 0; linked < 2; linked++) { /* and the menu offers no pairing, whatever the receiver was told */
        static join_ctx c;
        join_figures k = { 0 };
        fpvos_ui_link l;
        c.live_tx = c.pair_may = 1;
        c.ui_linked = linked;
        join_sample(&c, &k, &l);
        assert(l.linked == linked && !l.can_send);
    }
#else
    char *av[] = { (char *)"x", (char *)"tx-cal", (char *)"--live-tx", (char *)"--no-lock", (char *)"--no-txdfe", (char *)"--shots=1", NULL };
    R.flags = R.last = 1u;
    for (int n = 3; n <= 6; n++) assert(cmd_tx_cal(n, av) == 2 && !R.pwr_sets && !R.shots);
#endif
    puts("fpvos_tx_lock_test: service ok");
    return 0;
}
#elif defined(LOCK_SESSION)
int main(int argc, char **argv) {
    char dir[] = "/tmp/fpvos_tx_lock_XXXXXX", sub[64];
    (void)argv;
    (void)on_signal;
    (void)other_main;
    if (argc > 1) { /* a receiver was started */
        note('!');
        return 1;
    }
    assert(mkdtemp(dir));
    snprintf(sub, sizeof sub, "%s/fpvos", dir);
    assert(!mkdir(sub, 0755) && !setenv("TG_RUN_ROOT", dir, 1) && !setenv("TG_DATA_DIR", dir, 1));
    for (g_pair = 0; g_pair < 2; g_pair++) {
        assert(end(start("SSSS")) == 1 && !*events()); /* no receiver, no radio */
        assert(!locked());                             /* and nobody else is kept out */
    }
    puts("fpvos_tx_lock_test: session ok");
    return 0;
}
#elif defined(LOCK_ARGS)
static int g_to;
const char *fpvos_run_root(void) { return "/tmp/fpvos_tx_lock_none"; }

/* In the process of the receiver: its options, one after the other */
static int caught(const char *path, char *const *argv) {
    (void)path;
    for (int i = 0; argv[i]; i++) if (write(g_to, argv[i], strlen(argv[i])) < 0 || write(g_to, " ", 1) != 1) _exit(2);
    _exit(0);
}

int main(void) {
    const ar8030_picture_mode mode = { .width = 1280u, .height = 720u, .fps = 90u };
    assert(!setenv("FPVOS_SETTINGS", "no-such-file", 1));
    for (int pair = 0; pair < 2; pair++) for (int m = 0; m < 2; m++) {
        char all[1024];
        int p[2], st;
        size_t n = 0;
        assert(pipe(p) == 0);
        g_to = p[1];
        const pid_t pid = child_start("/assets", 24, pair, m ? &mode : NULL);
        assert(pid > 0 && close(p[1]) == 0);
        for (ssize_t k; n < sizeof all - 1u && (k = read(p[0], all + n, sizeof all - 1u - n)) > 0;) n += (size_t)k;
        all[n] = 0;
        assert(close(p[0]) == 0 && waitpid(pid, &st, 0) == pid && st == 0);
        assert(!strncmp(all, "fpvos_view join --session ", 26) && !!strstr(all, "--bind") == pair);
        assert(!strstr(all, "--live-tx") && !strstr(all, "--tx-"));
    }
    puts("fpvos_tx_lock_test: receiver ok");
    return 0;
}
#endif
