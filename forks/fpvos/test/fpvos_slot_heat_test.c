/*
 * fpvos_slot_heat_test.c — How hot the transmitter is, on its way from the radio core's own words to the receiver: written into a slot's
 * telemetry by the bridge (stream_tlm() of dsp/m7/ap_fpvos.c, cut out of it into ap_stream_tlm.inc: .github/workflows/ci.yml), sent
 * short over USB, unfolded (slot_unfold() of service/s2_loader.c, which is only built for the goggles, the same way) and copied. In every kind of slot, or the pilot is told of another temperature than
 * the one that is measured, or of none.
 * Where the two are called, and with which place in the slot, is not run here: ci.yml looks for those three lines.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include "../service/s2_loader.c" /* first: it says itself which functions of the system it wants */

#undef NDEBUG
#include <assert.h>
#include <sys/mman.h>

#include "fpvos_ant_sel.h"
#include "fpvos_combine.h"
#include "fpvos_goggles_heat.h"
#include "fpvos_heat_log.h"
#include "fpvos_l1c_lite.h"
#include "fpvos_reply_loop.h"

/* ---- What the bridge's function takes the other words from ---- */
static fpvos_reply_loop g_loop;
static fpvos_comb g_comb;
static struct { uint32_t looks, asked, guessed, spoilt, short_of, us; } g_early;
static struct fpvos_ant_sel g_ant_sel;
static uint8_t g_ant_inited;
static uint32_t g_ant_levels, g_comb_tlm, g_comb_tlm2, g_rxg_tlm[4], g_correct_bb, g_correct_passes, g_correct_jobs, g_hops;
static struct { uint32_t tried[2], came[2], took[2]; } g_hurt;
static struct fpvos_heat_log g_heat_log;
static void sched_tlm(volatile uint32_t *tw) { for (int i = 0; i < 16; i++) tw[i] = 0xa0u + (uint32_t)i; }
static uint32_t hop_link_mhz(void) { return 0u; }

static struct fpvos_l1c_tx_tlm g_core; /* what the radio core says */
#undef FPVOS_L1C_TX_TLM_GLOBAL
#define FPVOS_L1C_TX_TLM_GLOBAL ((uintptr_t)&g_core)
#include "ap_stream_tlm.inc"
#include "slot_unfold.inc"

static uint32_t word(const uint8_t *slot, uint32_t at) {
    uint32_t v;
    memcpy(&v, slot + at, 4u);
    return v;
}

int main(void) {
    static const struct { const char *name; uint32_t payload, wire, tlm; } KIND[] = {
        { "what the DSP found in the symbols", S2_FIQ_WORDS_BYTES, S2_WIRE_WORDS, S2_WIRE_WORDS_TLM },
        { "the modem's search", S2_FIQ_SEEK_BYTES, S2_WIRE_WORDS, S2_WIRE_WORDS_TLM },
        { "a wide link's half burst", S2_FIQ_BURST_BYTES, FPVOS_BURST_SLOT, FPVOS_BURST_SLOT_TLM },
        { "samples, resampled", S2_FIQ_DDC_BYTES, S2_FIQ_SLOT_BYTES / 2u, S2_FIQ_TLM_OFF - S2_FIQ_SLOT_BYTES / 2u },
        { "samples", S2_FIQ_RAW2_BYTES, S2_FIQ_SLOT_BYTES, S2_FIQ_TLM_OFF },
    };
    /* the bridge knows 32 bits of an address */
    uint8_t *slot = mmap((void *)(uintptr_t)0x40000000u, S2_FIQ_SLOT_BYTES, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    static uint8_t copy[S2_FIQ_SLOT_BYTES];
    assert(slot != MAP_FAILED && (uintptr_t)slot <= UINT32_MAX - S2_FIQ_SLOT_BYTES);

    for (size_t i = 0; i < sizeof KIND / sizeof KIND[0]; i++) {
        /* amplifiers 71 and 88 C, the chip 93.4 C; valid, throttled, cut off; refused for heat; 0x1234 replies left out */
        g_core = (struct fpvos_l1c_tx_tlm){ .magic = FPVOS_L1C_TX_TLM_MAGIC, .temps_word = 71u | 88u << 8 | 934u << 16, .temp_flags = 7u | 0x1234u << 8,
                                            .reject_mask = FPVOS_TX_REJ_THERMAL_TRIP };
        g_heat_log = (struct fpvos_heat_log){ .seen = 0x7fu, .next = 6u, .fails[6] = 3u, .fail_why[6] = FPVOS_HEAT_STILL, .fail_raw[6] = 512u, .fail_still[6] = 600u, .longest[6] = 601u };
        memset(slot, 0x5a, S2_FIQ_SLOT_BYTES);
        memset(copy, 0xa5, sizeof copy);
        memcpy(slot + 28u, &KIND[i].payload, 4u);
        assert(slot_wire_bytes(slot) == KIND[i].wire);
        stream_tlm((uint32_t)(uintptr_t)slot + KIND[i].tlm);
        slot_unfold(slot, KIND[i].wire);
        s2_fiq_slot_copy(copy, slot);
        const uint8_t *const way[] = { slot, copy };
        for (int k = 0; k < 2; k++) {
            const uint32_t temps = word(way[k], S2_FIQ_TXTEMP_OFF), flags = word(way[k], S2_FIQ_TXFLAG_OFF);
            if (temps != g_core.temps_word || flags != (7u | (FPVOS_TX_REJ_THERMAL_TRIP & 0xffu) << 8 | 0x1234u << 16)) {
                fprintf(stderr, "%s, %s: temps 0x%08x flags 0x%08x\n", KIND[i].name, k ? "copied" : "unfolded", temps, flags);
                return 1;
            }
            assert(word(way[k], S2_FIQ_HEAT_OFF) == (6u | FPVOS_HEAT_STILL << 3 | 512u << 6 | 3u << 16 | FPVOS_HEAT_LOG_VALID) && word(way[k], S2_FIQ_HEAT_OFF + 4u) == (600u | 601u << 16));
            fpvos_goggles_heat h = { 0, 0 };
            assert(fpvos_goggles_heat_step(&h, temps, flags) == FPVOS_AIR_SAY_OWN_STOP && fpvos_goggles_heat_stopped(&h));
        }
        /* a radio core that has said nothing: nothing, not a temperature that was in the slot before */
        g_core.magic = 0u;
        stream_tlm((uint32_t)(uintptr_t)slot + KIND[i].tlm);
        slot_unfold(slot, KIND[i].wire);
        assert(!word(slot, S2_FIQ_TXTEMP_OFF) && !word(slot, S2_FIQ_TXFLAG_OFF));
    }
    printf("fpvos_slot_heat_test: ok\n");
    return 0;
}
