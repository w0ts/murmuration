/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * fpvos_ant_sel.h — 6-antenna RX gain tracking and autonomous 6R/4T (1T & 2T-CDD)
 * diversity selector for DJI Goggles 3 (Sparrow2 zv902).
 *
 * Pure freestanding C (no libc, no floating-point, no 64-bit division), shared
 * between the Sparrow2 AP bridge (dsp/m7/ap_fpvos.c) and host unit tests.
 *
 * Goggles 3 physical antenna topology (empirically verified via RF_GPIO_BANK2 sweep):
 *   RXDFE Lane 0 (RFIC0 Ch0) : ANT4 (headband Kapton #1, fixed RX-only)
 *   RXDFE Lane 1 (RFIC0 Ch1) : ANT5 (headband Kapton #2, fixed RX-only)
 *   RXDFE Lane 2 (RFIC1 Ch0) : b2 bit 0 == 0 -> ANT0 (fold-up #1, TX+RX)
 *                              b2 bit 0 == 1 -> ANT2 (nose #1,    TX+RX)
 *   RXDFE Lane 3 (RFIC1 Ch1) : b2 bit 1 == 0 -> ANT1 (fold-up #2, TX+RX)
 *                              b2 bit 1 == 1 -> ANT3 (nose #2,    TX+RX)
 *
 * Goggles N3 (S2_BOARD_N3): no switches. RXDFE lanes 0..3 are ANT0..3; ANT0 and ANT1 transmit too, ANT2 and ANT3 only
 * receive. So there is nothing to probe, and the transmitter chooses between ANT0, ANT1 and both.
 *
 * Design:
 *   - Per-physical-antenna RX gain memory (base, down) for ANT0..5 eliminates AGC
 *     transients whenever an SPDT switch flips on Lane 2 or Lane 3.
 *   - Gain-normalized calibrated RSSI in Q4 dBm (1/16 dB) uses the exact same
 *     FPVOS_TPC_RX_REF_HDB + 2*atten_step + fpvos_tpc_pwr_rel_hdb() reference as
 *     closed-loop TPC.
 *   - Zero-drop 6R probing flips ONLY ONE SPDT bit at a time (Lane 2 or Lane 3) in
 *     the quiet window between bursts while the other 3 antennas remain phase-locked
 *     in 4x4 CP-MRC/IRC. Hysteresis (+3 dB) + minimum dwell prevent chatter while
 *     exploring all 4 switch states (0x00..0x03, including mixed nose+fold-up).
 *   - TDD-reciprocity 4T selection picks the best Ch0 (ANT0|2) and Ch1 (ANT1|3) TX
 *     antennas from calibrated downlink RSSI. In AUTO mode it runs simultaneous
 *     2T-CDD when both chains are balanced (<= 5 dB delta, leave at >= 7 dB) and
 *     neither PA is thermally throttled, automatically falling back to full-power 1T
 *     on the stronger chain when one chain is deeply shadowed or hot.
 */
#ifndef FPVOS_ANT_SEL_H
#define FPVOS_ANT_SEL_H

#include <stdint.h>

#include "fpvos_tx_tpc.h"

#define FPVOS_ANT_PHYS_COUNT        6u
#if defined(S2_BOARD_N3)
#define FPVOS_ANT_SPDT              0     /* no antenna switches */
#define FPVOS_ANT_TX_LANES          2u    /* receive lanes that must be on to choose the transmit antenna */
#else
#define FPVOS_ANT_SPDT              1
#define FPVOS_ANT_TX_LANES          4u
#endif

#define FPVOS_ANT_RX_FIXED          0u
#define FPVOS_ANT_RX_AUTO           1u

#define FPVOS_ANT_TX_FIXED          0u
#define FPVOS_ANT_TX_AUTO_1T        1u
#define FPVOS_ANT_TX_AUTO_2T        2u
#define FPVOS_ANT_TX_AUTO           3u

/* Timing & hysteresis defaults (RSSI in Q4 = 1/16 dB; 16 = 1.0 dB). */
#define FPVOS_ANT_WARMUP_US         400000u   /* 400 ms after link-up before first probe */
#define FPVOS_ANT_PROBE_INT_US      5000000u  /* 5.0 s between probes when healthy & standby close */
#define FPVOS_ANT_PROBE_FAR_US      8000000u  /* 8.0 s when healthy & standby is > 8 dB weaker */
#define FPVOS_ANT_PROBE_FAST_US     600000u   /* 0.6 s when undiscovered, weak, or fading */
#define FPVOS_ANT_PROBE_COOLDOWN_US 2000000u  /* 2.0 s global gap between healthy probes on Ch0/Ch1 */
#define FPVOS_ANT_PROBE_DWELL_US    200000u   /* 200 ms probe dwell (1 full measurement tick) */
#define FPVOS_ANT_RX_DWELL_US       600000u   /* 600 ms minimum stay before switching RX again */
#define FPVOS_ANT_TX_DWELL_US       600000u   /* 600 ms minimum stay before switching TX again */

#define FPVOS_ANT_RX_HYST_Q4        48        /* +3.0 dB hysteresis for RX SPDT switch */
#define FPVOS_ANT_TX_HYST_Q4        48        /* +3.0 dB hysteresis for TX antenna / 1T chain switch */
#define FPVOS_ANT_TX_2T_ENTER_Q4    80        /* <= 5.0 dB Ch0/Ch1 delta -> enable 2T-CDD */
#define FPVOS_ANT_TX_2T_LEAVE_Q4    112       /* >= 7.0 dB Ch0/Ch1 delta -> fall back to 1T */
#define FPVOS_ANT_FADE_DROP_Q4      80        /* 5.0 dB drop below recent peak -> fast probe */
#define FPVOS_ANT_FAR_GAP_Q4        128       /* 8.0 dB weaker standby -> slow 8 s probe cadence */
#define FPVOS_ANT_WEAK_Q4           (-75 * 16)/* -75.0 dBm -> fast probe */

/* Physical antenna index (0..5) currently wired to RXDFE lane (0..3) at Bank 2 state `b2`. */
static inline uint32_t fpvos_ant_phys(uint32_t lane, uint32_t b2) {
    if (!FPVOS_ANT_SPDT) return lane & 3u;
    if (lane == 0u) return 4u;
    if (lane == 1u) return 5u;
    if (lane == 2u) return (b2 & 0x01u) ? 2u : 0u;
    return (b2 & 0x02u) ? 3u : 1u;
}

/* Gain-normalized calibrated RSSI in Q4 dBm (1/16 dB) matching fpvos_tx_tpc.h.
 * Returns 0 (invalid sentinel; valid RF RSSI is always negative, < -10 dBm) if rx_power == 0. */
static inline int32_t fpvos_ant_rssi_q4(uint32_t atten_step, uint32_t rx_power) {
    if (rx_power == 0u) return 0;
    int32_t hdb = FPVOS_TPC_RX_REF_HDB + (int32_t)atten_step * 4 + fpvos_tpc_pwr_rel_hdb(rx_power);
    return hdb * 8;
}

struct fpvos_ant_sel_in {
    uint64_t now_us;
    int      linked;
    uint32_t n_ant;            /* 2 or 4 active RX lanes */
    uint8_t  lane_valid[4];    /* 1 if gain telemetry valid & not waiting to settle */
    uint8_t  lane_atten[4];    /* active RFIC RX attenuation step (0..43) */
    uint32_t lane_pwr[4];      /* peak I^2+Q^2 since last tick (0 = no valid burst) */
    int      therm_throt;      /* 1 if L1C PA thermal throttle is active */
    uint32_t missed_streak;    /* consecutive missed bursts */
};

struct fpvos_ant_sel_out {
    int     rx_change;         /* 1 = switch RX Bank 2 to new_rx_b2 */
    uint8_t new_rx_b2;         /* 0..3 */
    uint8_t rx_changed_lane;   /* 2 or 3 (which lane's SPDT flipped) */
    int     tx_change;         /* 1 = switch TX route to (new_tx_cm, new_tx_b2) */
    uint8_t new_tx_cm;         /* 1=Ch0, 2=Ch1, 3=2T-CDD */
    uint8_t new_tx_b2;         /* 0..3 */
};

struct fpvos_ant_sel {
    uint8_t  rx_mode;          /* FPVOS_ANT_RX_* */
    uint8_t  tx_mode;          /* FPVOS_ANT_TX_* */
    uint8_t  rx_b2;            /* current HW RX Bank 2 state (0..3, may be probing) */
    uint8_t  active_rx_b2;     /* committed (non-probe) RX Bank 2 state (0..3) */
    uint8_t  tx_cm;            /* active TX chain mask (1, 2, or 3) */
    uint8_t  tx_b2;            /* active TX Bank 2 bits (0..3) */

    /* Probe state machine */
    uint8_t  probing;          /* 1 while a single-SPDT probe is active */
    uint8_t  probe_ch;         /* 0 = Lane 2 (b0), 1 = Lane 3 (b1) */
    uint8_t  next_probe_ch;    /* alternates 0 / 1 */
    uint8_t  probe_got;        /* 1 once standby antenna recorded a valid sample during probe */
    uint64_t link_up_us;
    uint64_t probe_start_us;
    uint64_t last_probe_any_us;
    uint64_t last_probe_us[2];
    uint64_t last_rx_sw_us[2];
    uint64_t last_tx_sw_us;

    /* Per-physical-antenna (ANT0..5) calibrated RSSI (Q4 dBm) and gain memory */
    int32_t  rssi_q4[FPVOS_ANT_PHYS_COUNT];
    uint8_t  rssi_known;       /* bitmask bits [5:0] */
    int32_t  lane_peak_q4[2];  /* slowly decaying peak RSSI for Lane 2 (ch0) / Lane 3 (ch1) */
    uint8_t  gain_base[FPVOS_ANT_PHYS_COUNT];
    uint8_t  gain_down[FPVOS_ANT_PHYS_COUNT];
    uint8_t  gain_known;       /* bitmask bits [5:0] */

    /* Telemetry counters */
    uint32_t rx_switches;
    uint32_t tx_switches;
    uint32_t probes;
};

static inline void fpvos_ant_sel_init(struct fpvos_ant_sel *s,
                                      uint8_t rx_mode, uint8_t tx_mode,
                                      uint8_t init_rx_b2, uint8_t init_tx_cm, uint8_t init_tx_b2) {
    if (!s) return;
    s->rx_mode        = rx_mode;
    s->tx_mode        = tx_mode;
    s->rx_b2          = init_rx_b2 & 0x03u;
    s->active_rx_b2   = s->rx_b2;
    s->tx_cm          = (init_tx_cm >= 1u && init_tx_cm <= 3u) ? init_tx_cm : 1u;
    s->tx_b2          = init_tx_b2 & 0x03u;
    s->probing        = 0u;
    s->probe_ch       = 0u;
    s->next_probe_ch  = 0u;
    s->probe_got      = 0u;
    s->link_up_us        = 0u;
    s->probe_start_us    = 0u;
    s->last_probe_any_us = 0u;
    s->last_probe_us[0]  = s->last_probe_us[1] = 0u;
    s->last_rx_sw_us[0] = s->last_rx_sw_us[1] = 0u;
    s->last_tx_sw_us  = 0u;
    s->rssi_known     = 0u;
    s->lane_peak_q4[0] = s->lane_peak_q4[1] = 0;
    s->gain_known     = 0u;
    for (uint32_t i = 0u; i < FPVOS_ANT_PHYS_COUNT; i++) {
        s->rssi_q4[i]   = 0;
        s->gain_base[i] = 0u;
        s->gain_down[i] = 0u;
    }
    s->rx_switches = 0u;
    s->tx_switches = 0u;
    s->probes      = 0u;
}

/* Save outgoing physical antenna's gain (base, down) for `lane` at `old_b2`, and return
 * incoming physical antenna's gain (base, down) for `lane` at `new_b2` (seeding from
 * outgoing gain if incoming has never been seen so AGC never slams to max gain). */
static inline void fpvos_ant_gain_swap(struct fpvos_ant_sel *s, uint32_t lane,
                                       uint8_t old_b2, uint8_t new_b2,
                                       uint32_t cur_base, uint32_t cur_down,
                                       uint32_t *out_base, uint32_t *out_down) {
    if (!s || lane >= 4u) return;
    uint32_t old_pa = fpvos_ant_phys(lane, old_b2);
    uint32_t new_pa = fpvos_ant_phys(lane, new_b2);
    s->gain_base[old_pa] = (uint8_t)cur_base;
    s->gain_down[old_pa] = (uint8_t)cur_down;
    s->gain_known |= (uint8_t)(1u << old_pa);
    if (s->gain_known & (1u << new_pa)) {
        if (out_base) *out_base = s->gain_base[new_pa];
        if (out_down) *out_down = s->gain_down[new_pa];
    } else {
        /* First time visiting standby antenna: start from current lane's gain. */
        s->gain_base[new_pa] = (uint8_t)cur_base;
        s->gain_down[new_pa] = (uint8_t)cur_down;
        if (out_base) *out_base = cur_base;
        if (out_down) *out_down = cur_down;
    }
}

/* Update active TX route primary antenna index (0..3) for AP closed-loop TPC reference. */
static inline uint8_t fpvos_ant_primary_tx(const struct fpvos_ant_sel *s) {
    if (!s) return 0u;
    uint8_t ch0_ant = (s->tx_b2 & 0x01u) ? 2u : 0u;
    uint8_t ch1_ant = (s->tx_b2 & 0x02u) ? 3u : 1u;
    if (s->tx_cm == 2u) return ch1_ant;
    if (s->tx_cm == 1u) return ch0_ant;
    /* In 2T-CDD, use the stronger chain (or ch0 if tied/unknown) as TPC reference. */
    if ((s->rssi_known & (1u << ch0_ant)) && (s->rssi_known & (1u << ch1_ant)) &&
        s->rssi_q4[ch1_ant] > s->rssi_q4[ch0_ant]) {
        return ch1_ant;
    }
    return ch0_ant;
}

/* The RX lane whose last 200 ms power control may go by, for TX antenna `tx_ant` (0..3). `b2`: Bank 2 during that time;
 * `probed`: the lane that was away on a probe then, or FPVOS_ANT_LANE_NONE. HIDDEN: it was the TX antenna's own, whose
 * level is not known this time; NONE: the TX antenna is on no lane. */
#define FPVOS_ANT_LANE_NONE         0xffu
#define FPVOS_ANT_LANE_HIDDEN       0xfeu
static inline uint32_t fpvos_ant_tpc_lane(uint32_t tx_ant, uint32_t b2, uint32_t probed) {
    if (!FPVOS_ANT_SPDT) return tx_ant < 2u ? tx_ant : FPVOS_ANT_LANE_NONE;
    if (tx_ant > 3u) return FPVOS_ANT_LANE_NONE;
    const uint32_t lane = 2u + (tx_ant & 1u);
    if (fpvos_ant_phys(lane, b2) == tx_ant) return lane;
    return lane == probed ? FPVOS_ANT_LANE_HIDDEN : FPVOS_ANT_LANE_NONE;
}

/* Pick best physical antenna for a given TX chain ch (0 -> ANT0|2, 1 -> ANT1|3) with hysteresis. */
static inline uint8_t fpvos_ant_pick_chain(const struct fpvos_ant_sel *s, uint32_t ch) {
    if (!FPVOS_ANT_SPDT) return (uint8_t)ch;
    uint8_t a_lo = (uint8_t)ch;        /* ANT0 (fold-up#1) or ANT1 (fold-up#2) */
    uint8_t a_hi = (uint8_t)(ch + 2u); /* ANT2 (nose#1)    or ANT3 (nose#2)    */
    int k_lo = (s->rssi_known & (1u << a_lo)) != 0u;
    int k_hi = (s->rssi_known & (1u << a_hi)) != 0u;
    uint8_t cur = (s->tx_b2 & (1u << ch)) ? a_hi : a_lo;
    if (!k_lo && !k_hi) return cur;
    if (k_lo && !k_hi) return a_lo;
    if (!k_lo && k_hi) return a_hi;
    uint8_t alt = (cur == a_hi) ? a_lo : a_hi;
    if (s->rssi_q4[alt] >= s->rssi_q4[cur] + FPVOS_ANT_TX_HYST_Q4) return alt;
    return cur;
}

/* Periodic 200 ms diversity evaluation tick (called alongside reply_tpc on AP). */
static inline void fpvos_ant_sel_tick(struct fpvos_ant_sel *s,
                                      const struct fpvos_ant_sel_in *in,
                                      struct fpvos_ant_sel_out *out) {
    if (!s || !in || !out) return;
    out->rx_change       = 0;
    out->new_rx_b2       = s->rx_b2;
    out->rx_changed_lane = 0u;
    out->tx_change       = 0;
    out->new_tx_cm       = s->tx_cm;
    out->new_tx_b2       = s->tx_b2;

    const uint64_t now = in->now_us;
    const uint32_t n_ant = (in->n_ant > 4u) ? 4u : in->n_ant;

    /* 1. Ingest calibrated RSSI for all active physical antennas. */
    for (uint32_t a = 0u; a < n_ant; a++) {
        if (!in->lane_valid[a] || in->lane_pwr[a] == 0u) continue;
        int32_t r = fpvos_ant_rssi_q4(in->lane_atten[a], in->lane_pwr[a]);
        if (r == 0) continue;
        uint32_t pa = fpvos_ant_phys(a, s->rx_b2);
        if (!(s->rssi_known & (1u << pa))) {
            s->rssi_q4[pa] = r;
            s->rssi_known |= (uint8_t)(1u << pa);
        } else if (s->probing && a == (2u + s->probe_ch)) {
            /* The last value is seconds old, and a probe gives one new one: averaged, a better antenna took several probes. */
            s->rssi_q4[pa] = r;
        } else {
            /* Steady 1/4 EMA. */
            s->rssi_q4[pa] = (s->rssi_q4[pa] * 3 + r) / 4;
        }
        if (s->probing && a == (2u + s->probe_ch)) s->probe_got = 1u;
        if (a >= 2u && !(s->probing && a == (2u + s->probe_ch))) {
            uint32_t ch = a - 2u;
            if (s->lane_peak_q4[ch] == 0 || s->rssi_q4[pa] > s->lane_peak_q4[ch]) {
                s->lane_peak_q4[ch] = s->rssi_q4[pa];
            } else {
                /* Slowly decay peak (~0.25 dB per 200 ms tick = 1.25 dB/s). */
                s->lane_peak_q4[ch] -= 4;
                if (s->lane_peak_q4[ch] < s->rssi_q4[pa]) s->lane_peak_q4[ch] = s->rssi_q4[pa];
            }
        }
    }

    if (!in->linked) {
        s->link_up_us = 0u;
        if (s->probing) {
            uint32_t ch = s->probe_ch;
            s->probing = 0u;
            s->rx_b2 = s->active_rx_b2;
            out->rx_change = 1;
            out->new_rx_b2 = s->rx_b2;
            out->rx_changed_lane = (uint8_t)(2u + ch);
        }
        return;
    }
    if (s->link_up_us == 0u) s->link_up_us = now;

    /* 2. Autonomous 6R single-SPDT probing & independent Ch0/Ch1 RX selection (quad mode only). */
    if (FPVOS_ANT_SPDT && s->rx_mode == FPVOS_ANT_RX_AUTO && n_ant == 4u) {
        if (s->probing) {
            int abort_probe = (in->missed_streak >= 3u);
            if (abort_probe || (now - s->probe_start_us >= FPVOS_ANT_PROBE_DWELL_US)) {
                uint32_t ch = s->probe_ch;
                uint32_t cand_pa = fpvos_ant_phys(2u + ch, s->rx_b2);
                uint32_t orig_pa = fpvos_ant_phys(2u + ch, s->active_rx_b2);
                int dwell_ok = (s->last_rx_sw_us[ch] == 0u) ||
                               (now - s->last_rx_sw_us[ch] >= FPVOS_ANT_RX_DWELL_US);
                int keep = (!abort_probe && s->probe_got && dwell_ok &&
                            (s->rssi_known & (1u << orig_pa)) &&
                            (s->rssi_q4[cand_pa] >= s->rssi_q4[orig_pa] + FPVOS_ANT_RX_HYST_Q4));
                if (keep) {
                    s->active_rx_b2      = s->rx_b2;
                    s->rx_switches++;
                    s->last_rx_sw_us[ch] = now;
                    s->lane_peak_q4[ch]  = s->rssi_q4[cand_pa];
                } else {
                    s->rx_b2             = s->active_rx_b2;
                    out->rx_change       = 1;
                    out->new_rx_b2       = s->rx_b2;
                    out->rx_changed_lane = (uint8_t)(2u + ch);
                }
                s->probing           = 0u;
                s->last_probe_any_us = now;
                s->last_probe_us[ch] = now;
                s->next_probe_ch     = (uint8_t)(ch ^ 1u);
            }
        } else if (now - s->link_up_us >= FPVOS_ANT_WARMUP_US && in->missed_streak == 0u) {
            /* Check next_probe_ch first, then the other lane if it urgently needs a probe. */
            for (uint32_t k = 0u; k < 2u; k++) {
                uint32_t ch = (s->next_probe_ch ^ k) & 1u;
                uint32_t act_pa = fpvos_ant_phys(2u + ch, s->active_rx_b2);
                uint32_t stb_pa = act_pa ^ 2u;
                int undiscovered = !(s->rssi_known & (1u << stb_pa));
                int weak = (s->rssi_known & (1u << act_pa)) && (s->rssi_q4[act_pa] < FPVOS_ANT_WEAK_Q4);
                int faded = (s->rssi_known & (1u << act_pa)) && (s->lane_peak_q4[ch] != 0) &&
                            (s->rssi_q4[act_pa] + FPVOS_ANT_FADE_DROP_Q4 < s->lane_peak_q4[ch]);
                int urgent = undiscovered || weak || faded;
                if (!urgent && s->last_probe_any_us != 0u &&
                    (now - s->last_probe_any_us < FPVOS_ANT_PROBE_COOLDOWN_US)) {
                    continue;
                }
                int far_weaker = !urgent && (s->rssi_known & (1u << act_pa)) && (s->rssi_known & (1u << stb_pa)) &&
                                 (s->rssi_q4[stb_pa] + FPVOS_ANT_FAR_GAP_Q4 < s->rssi_q4[act_pa]);
                uint64_t interval = urgent
                                  ? (uint64_t)FPVOS_ANT_PROBE_FAST_US
                                  : (far_weaker ? (uint64_t)FPVOS_ANT_PROBE_FAR_US
                                                : (uint64_t)FPVOS_ANT_PROBE_INT_US);
                int due = (s->last_probe_us[ch] == 0u)
                        ? (k == 0u || undiscovered)
                        : (now - s->last_probe_us[ch] >= interval);
                if (due) {
                    s->rx_b2          = (uint8_t)(s->active_rx_b2 ^ (1u << ch));
                    s->probing        = 1u;
                    s->probe_ch       = (uint8_t)ch;
                    s->probe_start_us = now;
                    s->probe_got      = 0u;
                    s->probes++;
                    out->rx_change       = 1;
                    out->new_rx_b2       = s->rx_b2;
                    out->rx_changed_lane = (uint8_t)(2u + ch);
                    break;
                }
            }
        }
    }

    /* 3. Autonomous 4T TX route & 1T/2T-CDD selection (evaluated outside probes). */
    if (s->tx_mode != FPVOS_ANT_TX_FIXED && n_ant >= FPVOS_ANT_TX_LANES && !s->probing) {
        uint8_t best_ch0 = fpvos_ant_pick_chain(s, 0u);
        uint8_t best_ch1 = fpvos_ant_pick_chain(s, 1u);
        int k0 = (s->rssi_known & (1u << best_ch0)) != 0u;
        int k1 = (s->rssi_known & (1u << best_ch1)) != 0u;
        if (!k0 && !k1) return;

        uint8_t want_cm = s->tx_cm;
        int urgent_therm = 0;

        if (s->tx_mode == FPVOS_ANT_TX_AUTO_1T) {
            if (k0 && !k1) want_cm = 1u;
            else if (!k0 && k1) want_cm = 2u;
            else {
                int32_t r0 = s->rssi_q4[best_ch0], r1 = s->rssi_q4[best_ch1];
                if (s->tx_cm == 1u) want_cm = (r1 >= r0 + FPVOS_ANT_TX_HYST_Q4) ? 2u : 1u;
                else if (s->tx_cm == 2u) want_cm = (r0 >= r1 + FPVOS_ANT_TX_HYST_Q4) ? 1u : 2u;
                else want_cm = (r1 > r0) ? 2u : 1u;
            }
        } else if (s->tx_mode == FPVOS_ANT_TX_AUTO_2T) {
            if (in->therm_throt) {
                want_cm = (k1 && (!k0 || s->rssi_q4[best_ch1] > s->rssi_q4[best_ch0])) ? 2u : 1u;
                urgent_therm = (s->tx_cm == 3u);
            } else if (k0 && k1) {
                want_cm = 3u;
            }
        } else { /* FPVOS_ANT_TX_AUTO: dynamic 2T-CDD <-> 1T */
            if (in->therm_throt) {
                want_cm = (k1 && (!k0 || s->rssi_q4[best_ch1] > s->rssi_q4[best_ch0])) ? 2u : 1u;
                urgent_therm = (s->tx_cm == 3u);
            } else if (k0 && k1) {
                int32_t r0 = s->rssi_q4[best_ch0], r1 = s->rssi_q4[best_ch1];
                int32_t diff = (r0 >= r1) ? (r0 - r1) : (r1 - r0);
                if (s->tx_cm == 3u) {
                    if (diff >= FPVOS_ANT_TX_2T_LEAVE_Q4) want_cm = (r1 > r0) ? 2u : 1u;
                    else want_cm = 3u;
                } else {
                    if (diff <= FPVOS_ANT_TX_2T_ENTER_Q4) want_cm = 3u;
                    else if (s->tx_cm == 1u) want_cm = (r1 >= r0 + FPVOS_ANT_TX_HYST_Q4) ? 2u : 1u;
                    else want_cm = (r0 >= r1 + FPVOS_ANT_TX_HYST_Q4) ? 1u : 2u;
                }
            } else {
                want_cm = k0 ? 1u : 2u;
            }
        }

        uint8_t want_b2 = (uint8_t)(((best_ch0 == 2u) ? 1u : 0u) | ((best_ch1 == 3u) ? 2u : 0u));
        int changed = (want_cm != s->tx_cm) || ((want_b2 & want_cm) != (s->tx_b2 & want_cm));
        int dwell_ok = urgent_therm || (s->last_tx_sw_us == 0u) ||
                       (now - s->last_tx_sw_us >= FPVOS_ANT_TX_DWELL_US);
        if (changed && dwell_ok) {
            s->tx_cm         = want_cm;
            s->tx_b2         = want_b2;
            s->tx_switches++;
            s->last_tx_sw_us = now;
            out->tx_change   = 1;
            out->new_tx_cm   = want_cm;
            out->new_tx_b2   = want_b2;
        }
    }
}

/* Telemetry status word (S2_FIQ_ANT_DIV_OFF):
 *   [1:0]=rx_b2, [3:2]=tx_cm, [5:4]=tx_b2, [7:6]=mode,
 *   [15:8]=rx_switches, [23:16]=tx_switches, [31:24]=probes */
static inline uint32_t fpvos_ant_sel_pack_status(const struct fpvos_ant_sel *s) {
    if (!s) return 0u;
    uint32_t mode = 0u;
    if (s->tx_mode == FPVOS_ANT_TX_AUTO) mode = 3u;
    else if (s->tx_mode != FPVOS_ANT_TX_FIXED) mode = 2u;
    else if (s->rx_mode == FPVOS_ANT_RX_AUTO) mode = 1u;
    return ((uint32_t)(s->rx_b2 & 3u))
         | ((uint32_t)(s->tx_cm & 3u) << 2)
         | ((uint32_t)(s->tx_b2 & 3u) << 4)
         | (mode << 6)
         | ((s->rx_switches & 0xffu) << 8)
         | ((s->tx_switches & 0xffu) << 16)
         | ((s->probes & 0xffu) << 24);
}

/* Telemetry RSSI word (S2_FIQ_ANT_RSSI_OFF): packed 4x uint8 (dBm + 128) for ANT0..3 (0 = unknown). */
static inline uint32_t fpvos_ant_sel_pack_rssi(const struct fpvos_ant_sel *s) {
    if (!s) return 0u;
    uint32_t w = 0u;
    for (uint32_t i = 0u; i < 4u; i++) {
        if (!(s->rssi_known & (1u << i))) continue;
        int32_t dbm = (s->rssi_q4[i] >= 0) ? ((s->rssi_q4[i] + 8) / 16) : ((s->rssi_q4[i] - 8) / 16);
        uint32_t v = (uint32_t)fpvos_tpc_clamp(dbm + 128, 1, 255);
        w |= v << (i << 3);
    }
    return w;
}

#endif /* FPVOS_ANT_SEL_H */
