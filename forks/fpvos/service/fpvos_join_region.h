/*
 * fpvos_join_region.h: what the region (include/fpvos_region.h) changes in the receiver, all in one place. Part of fpvos_join.c, which includes it
 * once behind its join_ctx and has only the calls. c->region and c->over.. are used here alone.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_JOIN_REGION_H
#define FPVOS_JOIN_REGION_H

/* What the region allows the air unit: the one set by hand, else DJI's country `cc`; the least if that file is damaged. `name`: which, for the log */
static fpvos_region join_region_of(const char *cc, const char **name) {
    char path[320];
    const char *data = getenv("TG_DATA_DIR");
    const int n = snprintf(path, sizeof path, "%s/" FPVOS_REGION_FILE, data && *data ? data : TG_PATH_DATA "/fpvos");
    const fpvos_region_name *hand = n > 0 && (size_t)n < sizeof path ? fpvos_region_hand(path) : &k_fpvos_region_bad;
    *name = hand ? hand->name : "DJI region file";
    return fpvos_region_of(hand ? hand->cc : cc);
}

/* ---- The width ---- */

static uint32_t join_links(join_ctx *c) {
    pthread_mutex_lock(&c->s_mu);
    const uint32_t links = c->link.links;
    pthread_mutex_unlock(&c->s_mu);
    return links;
}

/* Whether the air unit may still change its channel by itself, to any of them: until it is where it was told to go in this very link, it may be in
 * AUTO HOP from before, or from another receiver */
static int join_moving(join_ctx *c, int chosen) {
    const fpvos_place *p = &c->place;
    if (!p->begun || p->step || p->failed || chosen != p->chosen) return 1; /* (as the receiver starts there is no s_mu yet, and none has begun) */
    return join_links(c) != p->links;
}

/* What comes at present, MHz */
static int join_mhz(join_ctx *c, uint64_t now) {
    const uint64_t came = __atomic_load_n(&c->burst_us, __ATOMIC_RELAXED);
    return came && now < came + WIDTH_GONE_US ? (int)(__atomic_load_n(&c->burst_head[6], __ATOMIC_RELAXED) & 0xffu) : 5;
}

/* Where the link is settled, kept until the air unit is told something else: join_place() begins anew while another choice waits */
static void join_settled(join_ctx *c) {
    const fpvos_place *p = &c->place;
    if (p->begun && !p->step && !p->failed) c->place_on = p->chosen, c->place_links = p->links;
}

/* `fit` MHz on the channel in use: how much of it on those that `chosen` may lead to */
static int join_width_at(const join_ctx *c, int fit, int chosen, int moving) {
    if (chosen == FPVOS_CH_AUTO && !moving) return fit; /* it has moved, once */
    for (int i = 0; i < FPVOS_NCH; i++) if (moving || chosen <= 0 || FPVOS_CH[i].index == chosen) fit = fpvos_region_width(fit, FPVOS_CH[i].mhz, &c->region);
    return fit;
}

/* Up to `most` MHz, as far as the signal stays in the region's band: on the channel in use, and on those it may be on next. */
static int join_width_fits(join_ctx *c, int most) {
    int fit = fpvos_region_width(most, (int)(open8030_channel_freq_khz(c->channel) / 1000u), &c->region);
    if (!c->session && !getenv("FPVOS_AIR")) return fit; /* nobody tells it to go (join_place()) */
    const int chosen = fpvos_ch_load(c->data);
    join_settled(c);
    /* another choice waits until it is disarmed (join_place()): so does its width. Until then the link stays where it was settled, in this very link */
    if (!c->width_free && c->place_on && chosen != c->place_on && join_links(c) == c->place_links) return join_width_at(c, fit, c->place_on, 0);
    const int moving = join_moving(c, chosen);
    return join_width_at(c, fit, chosen, moving);
}

/* ---- The air unit's power ---- */

#define JOIN_OVER_US 10000000u /* for so long the air unit may take over a lower power, then the pilot is told */

/* Once a second, once the air unit's report is there: it is above the region's limit. It is asked for less as long as that lasts; the link stays, for it
 * may be flying. Returns the power to ask for */
static int join_over(join_ctx *c, int power, unsigned is, int linked, uint64_t now) {
    const int over = linked && c->air.heard ? fpvos_region_over((int)is, &c->region) : 0;
    if (!over) {
        c->over = c->over_told = 0;
        c->over_us = 0u;
        return power;
    }
    if (!c->over_us) c->over_us = now;
    if (c->air.power_tries >= FPVOS_AIR_TRIES) c->air.power_tries = 1u;
    /* it does not say which levels it has: one that all have */
    return power || now - c->over_us < JOIN_OVER_US ? power : fpvos_region_power(101, &c->region);
}

/* Whether the goggles' own heat was told in this second (join_own_heat(), before this): one of its two places is worse than a second ago */
static int join_heat_told(join_ctx *c) {
    const int told = c->own.is > c->over_own || c->soc.warm > c->over_soc;
    c->over_own = c->own.is;
    c->over_soc = c->soc.warm;
    return told;
}

/* And after that second's other message, if any, heat first: the box has room for one. Else it is said in the next second, once. The strip has it as
 * long as it lasts */
static void join_over_tell(join_ctx *c, unsigned is, int other, uint64_t now) {
    char text[64];
    const int heat = join_heat_told(c);
    if (!c->over_us || now - c->over_us < JOIN_OVER_US) return;
    c->over = fpvos_region_over((int)is, &c->region);
    if (c->over_told == 1 || heat || other != FPVOS_AIR_SAY_NONE || !fpvos_air_text(FPVOS_AIR_SAY_OVER, c->over, text, sizeof text)) return;
    const int heard = fpvos_osd_link_say(&c->osd, FPVOS_AIR_SAY_OVER, c->over);
    if (heard || !c->over_told) printf("join: \"%s\"%s\n", text, heard ? "" : " (the goggles' UI does not listen)");
    c->over_told = heard ? 1 : -1;
}

/* ---- As it starts ---- */

/* After the command line, with c->channel, c->session and c->data. 0: it would send out of the band, so it must not begin. While it runs the region
 * stays: Home changes none then */
static int join_region_start(join_ctx *c) {
    char cc[4];
    const char *by = "";
    const int mhz = (int)(open8030_channel_freq_khz(c->channel) / 1000u);
    (void)s2_detect_region_block(cc); /* where the goggles are, whatever --region= says for our own transmitter */
    c->region = join_region_of(cc, &by);
    if (c->air_fixed > fpvos_region_dbm(&c->region)) c->air_fixed = fpvos_region_dbm(&c->region);
    if (c->live_tx && !fpvos_region_has(mhz, &c->region)) {
        fprintf(stderr, "join: channel %u, %d MHz, is not in the band of this region (%s, DJI: %s): no transmitting there\n", c->channel, mhz, by, cc);
        return 0;
    }
    const int fits = c->widths.most && c->data ? join_width_fits(c, c->widths.most) : c->widths.most;
    if (fits < c->widths.most && c->widths.fixed) {
        fprintf(stderr, "join: %d MHz on channel %u leave the band of this region (%s, DJI: %s)\n", c->widths.most, c->channel, by, cc);
        return 0;
    }
    if (fits < c->widths.most) fpvos_width_most(&c->widths, fits);
    printf("join: region %s (DJI: %s): air unit up to %d mW, %d to %d MHz: up to %d MHz wide on channel %u\n", by, cc, c->region.mw, c->region.from, c->region.to,
           c->widths.most ? c->widths.most : 5, c->channel);
    return 1;
}

/* The bench's probe of `wide` MHz, 0: none. 0: it leaves the band */
static int join_region_probe(const join_ctx *c, int wide) {
    const int mhz = (int)(open8030_channel_freq_khz(c->channel) / 1000u);
    if (!wide || !c->live_tx || fpvos_region_width(wide, mhz, &c->region) == wide) return 1;
    fprintf(stderr, "join: a probe of %d MHz on channel %u leaves the band of this region\n", wide, c->channel);
    return 0;
}

#endif /* FPVOS_JOIN_REGION_H */
