/*
 * fpvos_heat_ap_test.c — The bridge's own measuring code (ap_thermal_* of dsp/m7/ap_fpvos.c, cut out of it into
 * ap_thermal.inc: .github/workflows/ci.yml) against a simulated converter: what does the radio core get to see when a sensor,
 * or the whole converter, breaks? A blind sensor must never look cool.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "../gen/tg_fpvos_contract.h"
#include "fpvos_l1c_lite.h"
#include "fpvos_thermal.h"
#include "fpvos_heat.h"
#include "fpvos_heat_told.h"
#include "fpvos_tx_pwr.h"

static uint32_t *reg(uint32_t addr);
static uint16_t reg16(uint32_t addr);
static struct fpvos_l1c_temp g_box;
static uint32_t g_tsen4; /* beside it: the fifth */
#define REG32(a)    (*(volatile uint32_t *)reg(a))
#define S2_REG16(a) reg16(a)
#define S2_REG8(a)  ((uint8_t)*reg(a))
static void cm7_dsb(void) {}
static void cm7_nop(void) {}

static uint32_t g_now_ms, g_cyc;
#define AP_CYC_PER_MS 1000u
static uint32_t cm7_cycles(void);
static void cm7_delay_cycles(uint32_t n) { g_cyc += n; }
static uint32_t ap_now_ms(void) { return g_now_ms; }

static uint32_t g_cyc_per_ms, g_thermal_ok, g_thermal_ms, g_thermal_pa0_seq, g_thermal_pa1_seq, g_thermal_die_seq;
static struct fpvos_heat_look g_heat;
static struct fpvos_heat_log g_heat_log;

#undef FPVOS_L1C_TEMP_GLOBAL
#undef FPVOS_HEAT_TSEN4_GLOBAL
#define FPVOS_HEAT_TSEN4_GLOBAL ((uintptr_t)&g_tsen4)
#define FPVOS_L1C_TEMP_GLOBAL ((uintptr_t)&g_box)
#include "ap_thermal.inc"

/* ---- The converter ---- */
static struct { int dead, no_ext, no_tsen; uint16_t ext[12], tsen[5]; uint32_t stat; } g_adc;

static uint32_t cm7_cycles(void) { return g_cyc += 10u; }

static uint32_t *reg(uint32_t addr)
{
    static struct { uint32_t addr, val; } r[256];
    static unsigned n;
    unsigned i = 0;
    while (i < n && r[i].addr != addr) i++;
    if (i == n) r[n++].addr = addr;
    static uint32_t *clear;
    if (clear && *clear) g_adc.stat &= ~*clear, *clear = 0u; /* write 1 to clear */
    if (addr == SARADC_BASE + 0x54u) clear = &r[i].val;
    if (addr == SARADC_BASE + 0x50u) {
        r[i].val = g_adc.stat;
        if (!g_adc.dead) g_adc.stat |= (g_adc.no_ext ? 0u : SARADC_EOC_EXT) | (g_adc.no_tsen ? 0u : SARADC_EOC_TSEN); /* done by the next look */
    }
    if (addr == SARADC_BASE + 0xd4u) r[i].val &= ~0x10u; /* the reset is over at once */
    return &r[i].val;
}

static uint16_t reg16(uint32_t addr)
{
    if (addr >= SARADC_BASE + 0x88u) return g_adc.tsen[(addr - SARADC_BASE - 0x88u) / 2u];
    return g_adc.ext[(addr - SARADC_BASE - 0x58u) / 2u];
}

static int fails;
static const char *g_case = "";
#define CHECK(c)                                                                                  \
    do {                                                                                          \
        if (!(c)) {                                                                               \
            fprintf(stderr, "%s:%d: %s: CHECK failed: %s\n", __FILE__, __LINE__, g_case, #c);     \
            fails++;                                                                              \
        }                                                                                         \
    } while (0)

/* ---- The radio core, as txdfe.c looks at the box ---- */
static struct fpvos_therm_watch g_watch;
static struct fpvos_heat_proof g_proof;
static struct fpvos_tx_temps g_t;
static int look(void)
{
    const uint32_t seq[3] = { g_box.pa0_seq, g_box.pa1_seq, g_box.die_seq };
    const int ok = fpvos_therm_watch_update(&g_watch, g_box.magic == FPVOS_L1C_TEMP_MAGIC, seq, 1);
    fpvos_heat_proof_tick(&g_proof, ok, seq);
    fpvos_tx_temps_eval(ok ? (int16_t)g_box.pa_ch0_c : 0, ok ? (int16_t)g_box.pa_ch1_c : 0, ok ? (int16_t)g_box.soc_die_d10 : 0, &g_t);
    return g_t.valid && !g_t.cutoff && fpvos_heat_proven(&g_proof);
}

/* `ms` later: how many of the looks, ten a second, would have let it transmit. `noise`: the lowest bit moves as in a real converter. */
static uint16_t *g_held, g_held_raw; /* this number stands still whatever happens */
static uint32_t run(uint32_t ms, int noise)
{
    uint32_t yes = 0u;
    for (uint32_t m = 0u; m < ms; m += 10u, g_now_ms += 10u) {
        if (noise && m % 700u == 0u)
            for (uint32_t i = 0u; i < 5u; i++) g_adc.tsen[i] ^= 1u, g_adc.ext[4u + (i & 1u)] ^= (uint16_t)(i < 2u);
        if (g_held) *g_held = g_held_raw;
        ap_thermal_poll();
        if (m % 100u == 90u) yes += (uint32_t)look();
    }
    return yes;
}

static uint16_t pa_raw(int c)
{
    for (uint16_t raw = 1004u; raw > 180u; raw--)
        if (fpvos_ntc_raw_to_c(raw) >= c) return raw;
    return 0u;
}
static uint16_t die_raw(int c) { return (uint16_t)(650 - c * 3376 / 1000); }
static void temps(int pa0, int pa1, int die)
{
    g_adc.ext[FPVOS_SARADC_CH_PA0] = pa_raw(pa0);
    g_adc.ext[FPVOS_SARADC_CH_PA1] = pa_raw(pa1);
    for (int i = 0; i < 5; i++) g_adc.tsen[i] = die_raw(die + i % 2);
}

static void boot(const char *name)
{
    g_case = name;
    memset(&g_adc, 0, sizeof g_adc);
    memset(&g_box, 0xa5, sizeof g_box); /* whatever was there */
    g_tsen4 = 0xa5a5a5a5u;
    memset(&g_heat, 0, sizeof g_heat);
    memset(&g_watch, 0, sizeof g_watch);
    memset(&g_proof, 0, sizeof g_proof);
    temps(50, 48, 52);
}

/* ---- What the receiver's log says of it ---- */
static struct fpvos_heat_told g_told;
static char g_log[2000];
static const char *told(int end)
{
    for (uint32_t i = 0u; i < FPVOS_HEAT_SENSORS; i++) { /* as the slots bring it */
        uint32_t w[2];
        fpvos_heat_log_words(&g_heat_log, w);
        fpvos_heat_told_take(&g_told, w);
    }
    memset(g_log, 0, sizeof g_log);
    FILE *f = fmemopen(g_log, sizeof g_log - 1u, "w");
    if (!f) return "no file";
    if (end) fpvos_heat_told_end(&g_told, f);
    else fpvos_heat_told_failures(&g_told, f);
    fclose(f);
    return g_log;
}
static void log_begins(const char *what)
{
    boot(what);
    memset(&g_heat_log, 0xff, sizeof g_heat_log); /* whatever an earlier session left: ap_thermal_init clears it */
    memset(&g_told, 0, sizeof g_told);
    ap_thermal_init();
    CHECK(run(5000u, 1) > 40u);
    CHECK(!strcmp(told(0), ""));
}

static void logs(void)
{
    char want[200];
    for (uint32_t s = 0u; s < FPVOS_HEAT_SENSORS; s++) {
        log_begins("the log: one sensor stands still");
        uint16_t *at = s < 2u ? &g_adc.ext[s == 0u ? FPVOS_SARADC_CH_PA0 : FPVOS_SARADC_CH_PA1] : &g_adc.tsen[s - 2u];
        *at = (uint16_t)(*at - 3u);
        g_held = at, g_held_raw = *at;
        CHECK(run(59000u, 1) == 590u && !strcmp(told(0), ""));
        (void)run(3000u, 1);
        snprintf(want, sizeof want, "join: heat sensor %s failed: no change for too long, last raw %u, the same for 60.0 s (failure 1)\n", fpvos_heat_name(s), g_held_raw);
        CHECK(!strcmp(told(0), want));
        (void)run(5000u, 1);
        CHECK(!strcmp(told(0), "")); /* once */
        g_held = NULL;
        *at = (uint16_t)(g_held_raw - 3u);
        CHECK(run(3000u, 1) > 20u && !strcmp(told(0), ""));
        g_held = at, g_held_raw = *at;
        (void)run(62000u, 1);
        CHECK(strstr(told(0), "(failure 2)") != NULL);
        g_held = NULL;
        const char *end = told(1);
        snprintf(want, sizeof want, " %s 6", fpvos_heat_name(s));
        CHECK(!strncmp(end, "join: heat sensors, longest without a change: PA0 ", 50) && strstr(end, want) && !strstr(end, "failed"));
        snprintf(want, sizeof want, " %s 0.", fpvos_heat_name(s ? 0u : 1u)); /* the other one kept moving */
        CHECK(strstr(end, want) != NULL);
    }

    log_begins("the log: a wire is open");
    g_adc.ext[FPVOS_SARADC_CH_PA1] = 1020u;
    CHECK(run(3000u, 1) < 5u);
    CHECK(strstr(told(0), "join: heat sensor PA1 failed: a number no working sensor gives, last raw 102") == g_log);

    log_begins("the log: another one moves");
    const uint16_t was = g_adc.tsen[4];
    for (int c = 50; c < 64; c++) {
        temps(c, c - 2, c + 2);
        g_adc.tsen[4] = was;
        (void)run(500u, 0);
    }
    CHECK(strstr(told(0), "join: heat sensor chip4 failed: no change while another one's moved, last raw ") == g_log && !strstr(g_log + 20, "join:"));

    log_begins("the log: the converter stops");
    g_adc.dead = 1;
    CHECK(run(900u, 1) > 0u && !strcmp(told(0), ""));
    (void)run(1500u, 1);
    CHECK(strstr(told(1), "join: heat sensor PA0 failed: no new reading, last raw ") == g_log && strstr(g_log, "chip4 failed: no new reading"));

    memset(&g_told, 0, sizeof g_told); /* the radio never ran */
    memset(&g_heat_log, 0, sizeof g_heat_log);
    CHECK(!strcmp(told(1), ""));
}

int main(void)
{
    boot("all well");
    ap_thermal_init();
    CHECK(g_box.magic == FPVOS_L1C_TEMP_MAGIC && g_box.pa_ch0_c == 50 && g_box.pa_ch1_c == 48);
    CHECK(g_tsen4 == g_adc.tsen[4] && g_box.tsen_raw[3] == g_adc.tsen[3]);
    CHECK(g_box.soc_die_d10 > 515 && g_box.soc_die_d10 < 535);
    CHECK(run(10000u, 1) >= 98u);
    CHECK(run(600000u, 1) == 6000u); /* the same temperature for ten minutes, with the converter's noise */
    for (int c = 50; c < 79; c++) { /* all warm up together */
        temps(c, c - 3, c + 4);
        CHECK(run(1000u, 1) == 10u);
    }

    boot("the converter never starts");
    g_adc.dead = 1;
    ap_thermal_init();
    CHECK(g_box.magic == 0u && run(30000u, 1) == 0u);

    for (int k = 0; k < 3; k++) {
        boot("the converter stops");
        ap_thermal_init();
        CHECK(run(5000u, 1) > 40u);
        g_adc.dead = k == 0, g_adc.no_ext = k == 1, g_adc.no_tsen = k == 2;
        (void)run(1200u, 1);
        CHECK(run(60000u, 1) == 0u);
    }

    /* A wire off, a short, or one of the chip's five at an end of its range: at once */
    static const uint16_t k_pa[] = { 0u, 1023u, 1019u, 1010u, 1005u, 179u, 100u };
    for (uint32_t i = 0u; i < 2u * sizeof k_pa / sizeof k_pa[0]; i++) {
        boot("an amplifier's sensor is broken");
        ap_thermal_init();
        CHECK(run(5000u, 1) > 40u);
        g_adc.ext[4u + (i & 1u)] = k_pa[i / 2u];
        (void)run(200u, 0);
        CHECK(run(3000u, 0) == 0u);
    }
    static const uint16_t k_die[] = { 0u, 1023u, 1022u, 1000u, 800u, 100u, 1u };
    for (uint32_t i = 0u; i < 5u * sizeof k_die / sizeof k_die[0]; i++) {
        boot("one of the chip's sensors is broken");
        ap_thermal_init();
        CHECK(run(5000u, 1) > 40u);
        g_adc.tsen[i % 5u] = k_die[i / 5u];
        (void)run(200u, 0);
        CHECK(run(3000u, 0) == 0u);
    }

    /* Conversions go on, and one number does not move while the rest warms up: found before the rest is at the throttle */
    for (uint32_t s = 0u; s < FPVOS_HEAT_SENSORS; s++) {
        boot("one sensor is stuck");
        ap_thermal_init();
        CHECK(run(5000u, 1) > 40u);
        uint16_t *at = s < 2u ? &g_adc.ext[s == 0u ? FPVOS_SARADC_CH_PA0 : FPVOS_SARADC_CH_PA1] : &g_adc.tsen[s - 2u];
        const uint16_t was = *at;
        int c = 50;
        uint32_t yes = 1u;
        for (; c < 75 && yes; c++) {
            temps(c, c - 2, c + 2);
            *at = was;
            yes = run(500u, 0) + run(500u, 0);
        }
        CHECK(!yes && c <= 62);
        *at = (uint16_t)(was - 3u); /* it moves again */
        (void)run(400u, 0);
        CHECK(run(1000u, 0) == 10u);
    }

    /* One number stands still, the others only make their noise: nothing gets 8 C warmer, and still it must not pass for a cool sensor */
    for (uint32_t s = 0u; s < FPVOS_HEAT_SENSORS; s++) {
        boot("one sensor stands still");
        ap_thermal_init();
        uint16_t *at = s < 2u ? &g_adc.ext[s == 0u ? FPVOS_SARADC_CH_PA0 : FPVOS_SARADC_CH_PA1] : &g_adc.tsen[s - 2u];
        CHECK(run(5000u, 1) > 40u);
        g_held = at, g_held_raw = *at;
        CHECK(run(50000u, 1) == 500u); /* the longest measured on a Goggles 3 was 9.2 s */
        (void)run(12000u, 1);
        CHECK(run(60000u, 1) == 0u);
        g_held = NULL;
        *at = (uint16_t)(g_held_raw - 3u);
        (void)run(400u, 0);
        CHECK(run(1000u, 0) == 10u);
    }

    boot("all numbers frozen");
    ap_thermal_init();
    CHECK(run(50000u, 0) > 490u);
    (void)run(12000u, 0);
    CHECK(run(60000u, 0) == 0u);
    temps(52, 50, 54);
    (void)run(400u, 0);
    CHECK(run(1000u, 0) == 10u);

    logs();

    if (fails) {
        fprintf(stderr, "fpvos_heat_ap_test: %d checks failed\n", fails);
        return 1;
    }
    printf("fpvos_heat_ap_test: OK\n");
    return 0;
}
