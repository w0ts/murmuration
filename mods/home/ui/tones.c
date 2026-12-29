/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "tones.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#include "radio_obey.h"

enum { MAGIC = 0x54 };
const char *const TONES_LABEL[TONES] = { "Brightness", "Contrast", "Colour" };

static int within(long v) { return v < -TONES_MOST ? -TONES_MOST : v > TONES_MOST ? TONES_MOST : (int)v; }

/* n numbers with one space between, and nothing else on the line */
static int numbers(const char *p, long *v, int n) {
    for (int i = 0; i < n; i++) {
        char *end;
        if (i && *p++ != ' ') return 0;
        if (*p != '-' && (*p < '0' || *p > '9')) return 0;
        v[i] = strtol(p, &end, 10);
        if (end == p) return 0;
        p = end;
    }
    if (*p == '\r') p++;
    return !*p || *p == '\n';
}

tones tones_read(const char *text) {
    tones t = { .camera = 0 };
    for (const char *p = text; p && *p; p = strchr(p, '\n'), p = p ? p + 1 : NULL) {
        long v[TONES];
        if (!strncmp(p, "camera=", 7)) { if (numbers(p + 7, v, 1) && v[0] >= 1 && v[0] <= TONES_CAMERAS) t.camera = (int)v[0] - 1; }
        else if (*p >= '1' && *p <= '0' + TONES_CAMERAS && p[1] == '=' && numbers(p + 2, v, TONES))
            for (int i = 0; i < TONES; i++) t.v[*p - '1'][i] = within(v[i]);
    }
    return t;
}

void tones_text(const tones *t, char *out, size_t cap) {
    size_t used = (size_t)snprintf(out, cap, "camera=%d\n", t->camera + 1);
    for (int c = 0; c < TONES_CAMERAS && used < cap; c++)
        used += (size_t)snprintf(out + used, cap - used, "%d=%d %d %d\n", c + 1, t->v[c][0], t->v[c][1], t->v[c][2]);
}

tones tones_step(const tones *t, int which, int by) {
    tones out = *t;
    out.v[t->camera][which] = within(t->v[t->camera][which] + (long)by);
    return out;
}

tones tones_camera(const tones *t, int by) {
    tones out = *t;
    out.camera = (t->camera + by + TONES_CAMERAS) % TONES_CAMERAS;
    return out;
}

tones tones_reset(const tones *t) {
    tones out = *t;
    memset(out.v[t->camera], 0, sizeof out.v[0]);
    return out;
}

uint32_t tones_word(const tones *t) {
    const int *v = t->v[t->camera];
    return (uint32_t)MAGIC << 24 | (uint32_t)(uint8_t)v[2] << 16 | (uint32_t)(uint8_t)v[1] << 8 | (uint8_t)v[0];
}

tones tones_load(const char *root) {
    char path[320], text[256];
    snprintf(path, sizeof path, "%s/" TONES_CONF, root);
    return tones_read(radio_read(path, text, sizeof text) > 0 ? text : "");
}

/* Never waits. Nobody listens: there is no picture, and the next one reads the file */
static void tell(const char *root, uint32_t word) {
    struct sockaddr_un a = { .sun_family = AF_UNIX };
    if (snprintf(a.sun_path, sizeof a.sun_path, "%s/" TONES_SOCKET, root) >= (int)sizeof a.sun_path) return;
    const int fd = socket(AF_UNIX, SOCK_DGRAM, 0);
    if (fd < 0) return;
    (void)sendto(fd, &word, sizeof word, MSG_DONTWAIT, (struct sockaddr *)&a, sizeof a);
    close(fd);
}

int tones_store(const char *root, const tones *t) {
    char path[320], text[256];
    tones_text(t, text, sizeof text);
    snprintf(path, sizeof path, "%s/" TONES_CONF, root);
    const int r = radio_text_store(path, text);         /* first: a picture that starts now reads it */
    tell(root, tones_word(t));
    return r;
}
