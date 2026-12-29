/* tones_test <empty folder>: Analog's picture values are the ones of its own viewer (forks/analog/tone.h, dgram.h), in the file
 * and over the socket. SPDX-License-Identifier: AGPL-3.0-or-later */
#include "tone.h"

#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

#include "tones.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

static int same(const tones *a, const tone_file_t *b) {
    int r = a->camera == b->camera;
    for (int c = 0; c < TONES_CAMERAS; c++) r = r && a->v[c][0] == b->set[c].bright && a->v[c][1] == b->set[c].contrast && a->v[c][2] == b->set[c].colour;
    return r;
}

static void as_analog(void) {
    static const char *const TEXT[] = { "", "camera=2\n1=3 0 -2\n2=-10 10 7\n", "camera=9\n1=99 -99 1\n5=1 1 1\n", "camera=3\r\n3=1 2 3\r\n4=1 2\n", "1=1  2 3\n2= 1 2 3\nx\n4=4 5 6",
                                        "camera=\n1\n=\n2=99999999999999999999 0 0" };
    CHECK(TONES_CAMERAS == TONE_CAMERAS && TONES_MOST == TONE_MOST);
    CHECK(strstr(TONES_CONF, "/" TONE_FILE) && !strcmp(TONES_SOCKET, "run/" TONE_SOCKET));
    for (size_t i = 0; i < sizeof TEXT / sizeof *TEXT; i++) {
        tone_file_t theirs;
        char ours_text[256], their_text[256];
        const tones ours = tones_read(TEXT[i]);
        tone_parse(&theirs, TEXT[i]);
        CHECK(same(&ours, &theirs));
        CHECK(tones_word(&ours) == tone_pack(theirs.set[theirs.camera]));
        tones_text(&ours, ours_text, sizeof ours_text);
        CHECK(tone_print(their_text, sizeof their_text, &theirs) > 0 && !strcmp(ours_text, their_text));
    }
}

static void steps(void) {
    tones t = tones_read("camera=2\n1=1 1 1\n2=9 0 -9\n");
    t = tones_step(&t, 0, 1); t = tones_step(&t, 0, 1);
    CHECK(t.v[1][0] == 10 && t.v[0][0] == 1);
    const tones r = tones_reset(&t);
    CHECK(!r.v[1][0] && !r.v[1][2] && r.v[0][0] == 1 && t.v[1][0] == 10);
    t = tones_camera(&t, -1); CHECK(t.camera == 0);
    t = tones_camera(&t, -1); CHECK(t.camera == 3);
    t = tones_camera(&t, 1); CHECK(t.camera == 0);
}

static void heard(void) {
    const char *const dirs[] = { "data", "data/analog", "run", "run/analog" };
    for (int i = 0; i < 4; i++) CHECK(mkdir(dirs[i], 0755) == 0);
    struct sockaddr_un a = { .sun_family = AF_UNIX, .sun_path = TONES_SOCKET };
    tones t = tones_read("camera=1\n1=-3 4 5\n");
    CHECK(tones_store(".", &t) == 0);                   /* nobody listens: saved all the same */
    const int fd = socket(AF_UNIX, SOCK_DGRAM, 0);
    CHECK(fd >= 0 && bind(fd, (struct sockaddr *)&a, sizeof a) == 0);
    t = tones_step(&t, 0, -1);
    uint32_t w = 0;
    CHECK(tones_store(".", &t) == 0 && recv(fd, &w, sizeof w, MSG_DONTWAIT) == sizeof w);
    const tone_set_t s = tone_unpack(w);
    CHECK(s.bright == -4 && s.contrast == 4 && s.colour == 5);
    const tones again = tones_load(".");
    CHECK(!memcmp(&again, &t, sizeof t));
    CHECK(tones_store("nowhere", &t) == -1);
    close(fd);
}

int main(int argc, char **argv) {
    if (argc != 2 || chdir(argv[1]) != 0) return 2;
    as_analog();
    steps();
    heard();
    printf("tones: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
