/* receivers_side.c: the receivers' own headers, for receivers_side.rs. A command a line, an answer a line.
 *   rec <receiver> <its picture is on> <it records>     radio_rec.h, one round of its worker
 *   another <receiver>                                   the same for one that has run for a while
 *   tone <file> | word <number>                          Analog's tone.h: the camera, its four sets, the word for the socket; what the socket's word means
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include "radio_rec.h"
#include "tone.h"
static void tone(const char *text) {
    tone_file_t t;
    tone_parse(&t, text);
    printf("%d", t.camera);
    for (int i = 0; i < TONE_CAMERAS; i++) printf(" %d %d %d", t.set[i].bright, t.set[i].contrast, t.set[i].colour);
    printf(" %u %d %s %s\n", tone_pack(t.set[t.camera]), TONE_MOST, TONE_FILE, TONE_SOCKET);
}

int main(void) {
    static radio_rec r;
    char line[600], what[300], text[1024];
    int runs, on;
    unsigned word;
    setvbuf(stdout, NULL, _IOLBF, 0);
    while (fgets(line, sizeof line, stdin)) {
        if (sscanf(line, "rec %299s %d %d", what, &runs, &on) == 3) printf("%d\n", radio_rec_step(&r, what, runs, on));
        else if (sscanf(line, "another %299s", what) == 1) printf("%d\n", radio_rec_step(&(radio_rec){ .runs = 1, .said = 1 }, what, 1, 0));
        else if (sscanf(line, "word %u", &word) == 1) {
            const tone_set_t s = tone_unpack(word);
            printf("%d %d %d\n", s.bright, s.contrast, s.colour);
        } else if (sscanf(line, "tone %299s", what) == 1 && radio_read(what, text, sizeof text) >= 0) tone(text);
        else return 3;
    }
    return 0;
}
