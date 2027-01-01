/*
 * fpvos_probe.h — listen for the paired air unit, say whether it is on, and give the radio back. For another program, such as a home screen that offers
 * to start a session by itself:
 *
 *   fpvos_view look --data=DIR --channel=N --seq=N         or, from core.menu, "fpvos --look N"
 *
 * writes run/fpvos/seen, whole, before the radio is given back:
 *
 *   boot=<boot id> seq=<N, as asked>
 *   seen id=<the air unit's address> channel=15 mhz=5839 age_ms=<n> state=<free|busy>
 *   end=<ok|nothing|failed|stopped> listened_ms=<n>
 *
 * SIGTERM ends it, and so does run/fpvos/leave. Whether an aircraft on DJI's link would be cut off is for who starts it to know; an armed one stops it, as it does a session.
 *
 * Two processes, as for a session. fpvos_look() holds the lock and watches the time (service/fpvos_look.c); its child, `fpvos_view probe --session`,
 * has the radio (service/fpvos_probe.c). It is not `join` without --live-tx: that opens the video plane and gets the reply scheduler ready. The child
 * uses the loader's receiving calls only.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_PROBE_H
#define FPVOS_PROBE_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "open8030_dev.h"
#include "open8030_mac.h"

#define FPVOS_PROBE_LISTEN_MS 5000  /* at most; it ends as soon as the air unit was heard */
#define FPVOS_PROBE_SPAN_MS   8500  /* listening ends then, however long the loading took */
#define FPVOS_LOOK_TERM_MS    9500  /* no answer by then: told to end, */
#define FPVOS_LOOK_KILL_MS    11000 /* then killed. DJI's firmware is back about 4 s later: 15 s in all */
#define FPVOS_LOOK_QUIT_MS    2000  /* told to end, and no answer for so long: killed */
#define FPVOS_LOOK_STOCK_MS   45000 /* it has answered and puts DJI's firmware back */
#define FPVOS_PROBE_PACKETS   3     /* from one address in a row. The outband's checksum gives 6 bits: one packet proves nothing */
#define FPVOS_PROBE_TEXT      256

enum { FPVOS_PROBE_OK, FPVOS_PROBE_NOTHING, FPVOS_PROBE_FAILED, FPVOS_PROBE_STOPPED };

typedef struct {
    uint8_t ground[4], air[4];  /* ours; the one that was heard last */
    int packets, busy;          /* from `air`, in a row; it serves somebody at this moment */
    int foreign;                /* packets of air units that are not ours: counted, not remembered */
    int64_t at_ms;              /* the last one from `air` */
} fpvos_probe_ear;

/* Whether the control message `b` of an air unit names our address as one that it serves */
static inline int fpvos_probe_ours(const open8030_ap_full_ctrl *full, const uint8_t *b, const uint8_t ground[4]) {
    open8030_ap_ext ext;
    if ((full->slot_records[0] & 7u) == 5u && (full->ext_bitmap & 1u) && full->length >= 43u && (b[32] & 1u) && !memcmp(b + 35, ground, 4u)) return 1;
    return open8030_parse_ap_ext(b + 28, (size_t)full->length - 28u, full->slot_records[0], &ext) == 0 && open8030_ap_ext_allows_peer(&ext, ground);
}

/* A packet whose header was right. 1: our air unit is recognised */
static inline int fpvos_probe_heard(fpvos_probe_ear *e, const open8030_mac_packet *pkt, int64_t now_ms) {
    open8030_ap_full_ctrl full;
    if (!pkt->outband || open8030_parse_ap_full(pkt->outband, pkt->outband_len, &full) != 0) return e->packets >= FPVOS_PROBE_PACKETS;
    if (full.slot_records[0] & 8u) return e->packets >= FPVOS_PROBE_PACKETS; /* pairing: it is anybody's */
    if (!fpvos_probe_ours(&full, pkt->outband, e->ground)) {
        e->foreign++;
        return e->packets >= FPVOS_PROBE_PACKETS;
    }
    if (memcmp(e->air, full.peer_id, 4u) != 0) {
        if (e->packets >= FPVOS_PROBE_PACKETS) return 1;
        e->packets = 0;
    }
    memcpy(e->air, full.peer_id, 4u);
    e->packets++;
    e->busy = (full.slot_records[0] & 7u) != 1u;
    e->at_ms = now_ms;
    return e->packets >= FPVOS_PROBE_PACKETS;
}

/* run/fpvos/seen. Only an answer "ok" names an air unit. Its length, 0: it does not fit */
static inline int fpvos_probe_say(char out[FPVOS_PROBE_TEXT], const char *boot, unsigned seq, int end, const fpvos_probe_ear *e,
                                  int channel, int mhz, int64_t now_ms, int listened_ms) {
    static const char *const END[] = { "ok", "nothing", "failed", "stopped" };
    char seen[128] = "";
    if (end == FPVOS_PROBE_OK)
        snprintf(seen, sizeof seen, "seen id=%02x%02x%02x%02x channel=%d mhz=%d age_ms=%d state=%s\n",
                 e->air[0], e->air[1], e->air[2], e->air[3], channel, mhz, (int)(now_ms - e->at_ms), e->busy ? "busy" : "free");
    const int n = snprintf(out, FPVOS_PROBE_TEXT, "boot=%s seq=%u\n%send=%s listened_ms=%d\n", boot, seq, seen, END[end], listened_ms);
    return n > 0 && n < FPVOS_PROBE_TEXT ? n : 0;
}

/* ---- service/fpvos_look.c ---- */

/* An armed aircraft, or another receiver has the radio: NULL, or why not */
const char *fpvos_look_refused(void);
/* Writes run/fpvos/seen. 0, or -1 */
int fpvos_look_answer(unsigned seq, int end, const fpvos_probe_ear *e, int channel, int mhz, int64_t now_ms, int listened_ms);
/* The whole look; the lock is held. The exit code */
int cmd_look(int argc, char **argv);

/* ---- service/fpvos_probe.c ---- */
int cmd_probe(int argc, char **argv); /* probe --session --data=DIR --channel=N --seq=N */

#endif /* FPVOS_PROBE_H */
