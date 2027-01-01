/*
 * fpvos_heat_watch.h: `tx-safe heat`, part of fpvos_tx_cal.c, which includes it once.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_HEAT_WATCH_H
#define FPVOS_HEAT_WATCH_H

#include "tg_contract.h"

/* Where DJI's program keeps its temperatures: read once, to compare */
#define HEAT_DJI_PA0 0x61000540u /* and amplifier 1 in the next word */
#define HEAT_DJI_DIE 0x61000714u

/* `tx-safe heat`: are the temperatures live? The radio only receives: no power is set and no scheduler is started. Beside each other what DJI's
 * program left when ours took the radio, what ours measures, the radio core's judgement of it, and the main chip's monitor; at the end the longest
 * time each raw number stayed the same (against FPVOS_HEAT_STILL_MS). 0: live and valid all the time. */
static int tx_heat_watch(uint32_t freq_khz, uint32_t seconds) {
    static const char *const k_name[FPVOS_HEAT_SENSORS] = { "PA0", "PA1", "chip0", "chip1", "chip2", "chip3", "chip4" };
    enum { WATCHED = FPVOS_HEAT_SENSORS, STEP_MS = 100 };
    uint32_t old_pa[2] = { 0u, 0u }, old_die = 0u, still[WATCHED] = { 0u }, most[WATCHED] = { 0u }, seq[3] = { 0u }, bad = 0u, looks = 0u, fifth = 0u;
    uint16_t raw[WATCHED] = { 0u }, low[WATCHED], high[WATCHED] = { 0u };
    s2_rx_stats rst;
    for (int i = 0; i < WATCHED; i++) low[i] = 0xffffu;
    if (s2_bridge_tune_5g(freq_khz / 1000u, 0x04u, &rst, 5000) != 0) {
        fprintf(stderr, "tx-safe: tune failed\n");
        return 1;
    }
    if (s2_bridge_read_shm(HEAT_DJI_PA0, old_pa, sizeof old_pa, 1000) == 0 && s2_bridge_read_shm(HEAT_DJI_DIE, &old_die, 4u, 1000) == 0)
        printf("heat: DJI's program left PA0=%dC PA1=%dC chip=%.1fC\n", (int16_t)old_pa[0], (int16_t)old_pa[1], 0.1 * (int16_t)old_die);
    for (uint32_t n = 0u; n < seconds * 1000u / STEP_MS && !g_stop; n++) {
        struct fpvos_l1c_temp t;
        struct fpvos_l1c_tx_tlm tlm;
        memset(&tlm, 0, sizeof tlm);
        if (s2_bridge_read_shm(FPVOS_L1C_TEMP_GLOBAL, &t, sizeof t, 1000) != 0 || s2_bridge_read_shm(FPVOS_HEAT_TSEN4_GLOBAL, &fifth, 4u, 1000) != 0) {
            fprintf(stderr, "tx-safe: the box cannot be read\n");
            return 1;
        }
        const uint16_t now[WATCHED] = { t.adc_raw[FPVOS_SARADC_CH_PA0], t.adc_raw[FPVOS_SARADC_CH_PA1], t.tsen_raw[0], t.tsen_raw[1],
                                        t.tsen_raw[2], t.tsen_raw[3], (uint16_t)fifth };
        for (int i = 0; i < WATCHED; i++) {
            still[i] = n && now[i] == raw[i] ? still[i] + STEP_MS : 0u;
            if (still[i] > most[i]) most[i] = still[i];
            if (now[i] < low[i]) low[i] = now[i];
            if (now[i] > high[i]) high[i] = now[i];
            raw[i] = now[i];
        }
        if (n % (5000u / STEP_MS) == 0u) {
            const int told = s2_bridge_tx_pwr_query(&tlm, 1000) == 0;
            const long soc = fpvos_soc_hottest(TG_PATH_SOC_MONITOR);
            const int live = t.magic == FPVOS_L1C_TEMP_MAGIC && t.pa0_seq != seq[0] && t.pa1_seq != seq[1] && t.die_seq != seq[2];
            looks += n != 0u;
            if (n && (!live || !told || (tlm.temp_flags & 0xdu) != 1u)) bad++; /* valid, no cutoff, seen to be live */
            printf("heat: %4us PA0=%dC PA1=%dC chip=%.1fC counts=(%u,%u,%u) %s radio core: flags=0x%x main chip=%.1fC raw=[%u,%u|%u,%u,%u,%u,%u]\n", n * STEP_MS / 1000u,
                   t.pa_ch0_c, t.pa_ch1_c, 0.1 * t.soc_die_d10, t.pa0_seq, t.pa1_seq, t.die_seq, !n ? "start" : live ? "live" : "NOT LIVE",
                   tlm.temp_flags & 0xffu, soc == FPVOS_SOC_NONE ? 0.0 : 1e-3 * (double)soc, now[0], now[1], now[2], now[3], now[4], now[5], now[6]);
            fflush(stdout);
            seq[0] = t.pa0_seq, seq[1] = t.pa1_seq, seq[2] = t.die_seq;
        }
        usleep(STEP_MS * 1000u);
    }
    for (int i = 0; i < WATCHED; i++) printf("heat: %s: raw %u to %u, the same for up to %.1f s\n", k_name[i], low[i], high[i], 1e-3 * most[i]);
    printf("tx-safe: === HEAT %s (%u of %u looks bad) ===\n", bad || !looks ? "FAIL" : "PASS", bad, looks);
    return bad || !looks ? 1 : 0;
}

#endif /* FPVOS_HEAT_WATCH_H */
