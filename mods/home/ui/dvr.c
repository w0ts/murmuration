/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "dvr.h"

#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>

#include "radio_rec.h"
#include "recorder.h"

enum { ANSWER_MS = 5000 };          /* HDZero waits for the panel first, Analog for DJI's source */

void dvr_init(dvr *d, const char *root, const char *boot) {
    *d = (dvr){ .seq = 0 };
    snprintf(d->root, sizeof d->root, "%s", root);
    snprintf(d->boot, sizeof d->boot, "%s", boot);
}

static int load(const dvr *d, const char *name, char *text, size_t cap) {
    char p[320];
    snprintf(p, sizeof p, "%s/%s", d->root, name);
    return radio_read(p, text, cap) > 0;
}

/* Told once: then it is no news */
static int why_look(dvr *d, const char *source) {
    char p[320], text[200], b[64], who[24];
    if (!load(d, RADIO_RECORD_WHY_FILE, text, sizeof text) || !radio_field(text, "boot", b, sizeof b) || strcmp(b, d->boot) != 0 ||
        !radio_field(text, "source", who, sizeof who) || strcmp(who, source) != 0 || !radio_field(text, "why", d->why, sizeof d->why)) return 0;
    snprintf(p, sizeof p, "%s/" RADIO_RECORD_WHY_FILE, d->root);
    (void)unlink(p);
    return 1;
}

int dvr_look(dvr *d, const char *source, int64_t now) {
    char text[200];
    const radio_recording r = radio_recording_parse(load(d, RADIO_RECORDING_FILE, text, sizeof text) ? text : "", d->boot);
    const int known = r.source[0] && !strcmp(r.source, source), on = known && r.on;
    const int changed = known != d->known || on != d->on || (on && r.since != d->since);
    d->known = known;
    d->on = on;
    d->since = r.since;
    const int why = why_look(d, source);
    if (why && d->asked && on != d->asked - 1) { d->asked = 0; return -1; }
    if (!d->asked) return changed || why;
    if (known && on == d->asked - 1) { d->asked = 0; return 1; }
    if (now < d->until) return changed;
    d->asked = 0;
    return -1;
}

int dvr_ask(dvr *d, const char *source, int on, int64_t now) {
    char p[320], text[200];
    const radio_record last = radio_record_parse(load(d, RADIO_RECORD_FILE, text, sizeof text) ? text : "", d->boot);
    d->seq = (last.seq > d->seq ? last.seq : d->seq) + 1;       /* also after a Home before this one */
    snprintf(p, sizeof p, "%s/" RADIO_RECORD_FILE, d->root);
    snprintf(text, sizeof text, "boot=%s\nseq=%u\nsource=%s\non=%d\n", d->boot, d->seq, source, on);
    if (radio_text_store(p, text) != 0) return -1;
    d->why[0] = 0;
    d->asked = 1 + on;
    d->until = now + ANSWER_MS;
    return 0;
}

/* Without a card its folder is there all the same, on the goggles' own storage. DCIM may be missing on a new card */
int64_t card_free(const char *folder) {
    char card[320], up[330];
    struct stat a, b;
    struct statvfs v;
    const char *slash = strrchr(folder, '/');
    if (!slash) return CARD_MISSING;
    snprintf(card, sizeof card, "%.*s", (int)(slash - folder), folder);
    snprintf(up, sizeof up, "%s/..", card);
    if (stat(card, &a) != 0 || stat(up, &b) != 0 || statvfs(card, &v) != 0) return CARD_MISSING;
#ifndef TG_HOST
    if (a.st_dev == b.st_dev) return CARD_MISSING;
#endif
    if (v.f_flag & ST_RDONLY) return CARD_LOCKED;
    return (int64_t)v.f_bavail * (int64_t)(v.f_frsize ? v.f_frsize : v.f_bsize);
}
