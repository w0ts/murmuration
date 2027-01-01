/*
 * background.c, osd_fonts.c and goggles_font.c with a made-up UI of DJI's: which file it gets, whose choice counts, and that a
 * missing or broken file leaves DJI's. On Linux only, as these replace functions of libc (given.sh).
 *   given_test <empty folder> <Home's assets> <a library that stands for tinkerglass's part>
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "background.h"
#include "background_choice.h"
#include "give.h"
#include "jpeg_ok.h"
#include "ofa.h"
#include "osd_fonts.h"

extern const void *last_res;
extern int reloads, views;
void *EwLoadResource(const void *res, const void *vmt);
void DuDisplayPortView_onConfigChanged(void *view);
unsigned long EwFntOpen(const void *res);
int EwFntGetGlyphMetrics(void *f, unsigned short code, int *ox, int *oy, int *w, int *h, int *advance);
int EwFntLoadGlyph(void *f, unsigned short code, void *memory);

static int bad, all_checks;
#define CHECK(x) do { all_checks++; if (!(x)) { bad++; printf("line %d: %s\n", __LINE__, #x); } } while (0)
#define DJIS "/system/etc/extern_bitmap/background_disconnect.jpg"
static char dir[200], home_default[64];     /* the background when nobody has chosen one, from mod.json */

static void put(const char *name, const char *text) {
    char p[400];
    snprintf(p, sizeof p, "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    if (!f || fputs(text, f) < 0 || fclose(f) != 0) { perror(p); exit(2); }
}
static void take_away(const char *name) { char p[400]; snprintf(p, sizeof p, "%s/%s", dir, name); (void)unlink(p); }
static int cfg_get(const char *mod, const char *key, char *out, int n) {       /* as tinkerglass: what is stored, else Home's default */
    char p[300], line[100];
    snprintf(p, sizeof p, "%s/%s.conf", dir, mod ? mod : "home");
    FILE *f = fopen(p, "r");
    const size_t len = strlen(key);
    int found = 0;
    while (f && !found && fgets(line, sizeof line, f)) if (!strncmp(line, key, len) && line[len] == '=') { found = 1; line[strcspn(line, "\n")] = 0; snprintf(out, (size_t)n, "%s", line + len + 1); }
    if (f) fclose(f);
    if (!found && mod) return -1;
    if (!found) snprintf(out, (size_t)n, "%s", !strcmp(key, "background") ? home_default : "dji");
    return (int)strlen(out);
}
static int path(int kind, const char *mod, char *out, int n) {
    if (kind == TG_PATH_KIND_CONFIG) return snprintf(out, (size_t)n, "%s/home.conf", dir);
    return snprintf(out, (size_t)n, "%s/%s-%s", dir, kind == TG_PATH_KIND_DATA ? "data" : "files", mod ? mod : "home");
}
static int font_lines;          /* of the log, about the letters of the flight OSD */
static void logs(char level, const char *mod, const char *fmt, ...) {
    char line[700];
    va_list ap;
    (void)level; (void)mod;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    font_lines += strstr(line, "DJI's atlases stay") || strstr(line, "OSD font");
}
static int ui_post(void (*fn)(void *), void *arg) { fn(arg); return 0; }
static const tg_display_api display = { .ui_post = ui_post };
static const void *service(const char *name, int version) { (void)version; return strcmp(name, TG_SERVICE_DISPLAY) ? NULL : &display; }

/* What DJI's UI gets for its picture: 1: this text, 0: another or none. Its size says the same */
static int gets(const char *want) {
    char b[64] = "";
    struct stat st;
    const int fd = open(DJIS, O_RDONLY), at = openat(AT_FDCWD, DJIS, O_RDONLY);
    if (fd < 0 || at < 0) return !want && fd < 0 && at < 0 && stat(DJIS, &st) != 0;
    const ssize_t n = read(fd, b, sizeof b - 1);
    close(fd);
    close(at);
    return want && n >= 0 && !strncmp(b, want, strlen(want)) && stat(DJIS, &st) == 0 && st.st_size >= n;
}
static void choose(const char *conf) { put("home.conf", conf); background_changed(); osd_fonts_changed(); }

/* A copy of one of Home's pictures as the user's own, with `n` bytes at `at` changed, and cut to `len` (0: whole) */
static void put_picture(const char *name, const char *asset, long at, const char *bytes, size_t n, size_t len) {
    static char b[600000];
    char p[400];
    snprintf(p, sizeof p, "%s/files-home/assets/%s.jpg", dir, asset);
    FILE *f = fopen(p, "r");
    size_t have = f ? fread(b, 1, sizeof b, f) : 0;
    if (!have || fclose(f) != 0) exit(2);
    memcpy(b + at, bytes, n);
    if (len) have = len;
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (!(f = fopen(p, "w")) || fwrite(b, 1, have, f) != have || fclose(f) != 0) exit(2);
}
static long frame_at(const char *asset) {       /* of the marker of its frame */
    char p[400], b[2000];
    snprintf(p, sizeof p, "%s/files-home/assets/%s.jpg", dir, asset);
    FILE *f = fopen(p, "r");
    const size_t n = f ? fread(b, 1, sizeof b, f) : 0;
    if (f) fclose(f);
    for (size_t i = 0; i + 1 < n; i++) if (b[i] == '\xff' && b[i + 1] == '\xc0') return (long)i;
    exit(2);
}
/* DJI's UI gets a picture as large as this one of Home's */
static int gets_like(const char *asset) {
    char p[400];
    struct stat want, st;
    snprintf(p, sizeof p, "%s/files-home/assets/%s.jpg", dir, asset);
    return gets("\xff\xd8\xff") && stat(p, &want) == 0 && stat(DJIS, &st) == 0 && st.st_size == want.st_size;
}
/* DJI's screensaver picture n is this one of Home's, NULL: DJI's own, there is none on this computer */
static int saver(int n, const char *asset) {
    char p[400], name[100];
    struct stat want, st;
    snprintf(name, sizeof name, "/system/etc/extern_bitmap/screenprotector_%d.jpg", n);
    const int fd = open(name, O_RDONLY);
    if (fd < 0) return !asset && stat(name, &st) != 0;
    close(fd);
    snprintf(p, sizeof p, "%s/files-home/assets/%s.jpg", dir, asset ? asset : "");
    return asset && stat(p, &want) == 0 && stat(name, &st) == 0 && st.st_size == want.st_size;
}
static int says(const char *line) {
    char p[300], b[GIVEN_MOST] = "";
    snprintf(p, sizeof p, "%s/given", dir);
    if (given_write(p, "abc") != 0) return 0;
    FILE *f = fopen(p, "r");
    if (f && fread(b, 1, sizeof b - 1, f) == 0) b[0] = 0;
    if (f) fclose(f);
    if (strstr(b, line)) return 1;
    printf("%s", b);
    return 0;
}
#define MINE "data-home/background_disconnect.jpg"
#define THEN "data-background/background_disconnect.jpg"

/* A picture that DJI's decoder may not be able to take is not given to it */
static void refused(const char *why, long at, const char *bytes, size_t n, size_t len) {
    char line[100];
    put_picture(MINE, "stars", at, bytes, n, len);
    background_changed();
    snprintf(line, sizeof line, "background=%s", why);
    CHECK(gets_like("plain"));
    CHECK(says(line));
}

static void own_picture_checks(void) {
    const long f = frame_at("stars");
    put_picture(MINE, "stars", 0, "", 0, 0); background_changed();
    CHECK(gets_like("stars") && says("background=ok\n"));
    refused("it is not a JPEG", 0, "GIF8", 4, 0);
    refused("it is not a baseline", f, "\xff\xc2", 2, 0);
    refused("it is not 1920 x 1080", f + 5, "\x04\x40", 2, 0);
    refused("it is not 1920 x 1080", f + 7, "\x07\x81", 2, 0);
    refused("it is stored in a way", f + 11, "\x21", 1, 0);
    refused("it is cut off", 0, "", 0, 40000);
    refused("it is cut off", 0, "", 0, 100);
    refused("it is damaged", 40000, "\xff\xda\x01", 3, 0);
}

/* mod.json's options, one after the other: all of ours in that order, then the user's own. DJI's decoder can take each of them */
static void choice_checks(const char *assets) {
    static char all[100000];
    char p[400];
    snprintf(p, sizeof p, "%s/../mod.json", assets);
    FILE *f = fopen(p, "r");
    if (!f || !fread(all, 1, sizeof all - 1, f) || fclose(f) != 0) { perror(p); exit(2); }
    const char *at = strstr(all, "\"background\": {\n      \"type\": \"enum\""), *def = at ? strstr(at, "\"default\": \"") : NULL;
    if (!def || sscanf(def, "\"default\": \"%63[^\"]", home_default) != 1 || !(at = strstr(at, "\"options\": ["))) { printf("%s: no background\n", p); exit(2); }
    at += strlen("\"options\": [");
    int n = 0;
    for (char name[64]; sscanf(at, " \"%63[^\"]\"", name) == 1; n++) {
        const int c = bg_decide(name, 1);
        CHECK(c == (n < BG_OURS_COUNT ? n : BG_MINE));
        if (c >= 0) {
            snprintf(p, sizeof p, "%s/%s.jpg", assets, BG_OURS[c].slug);
            const char *why = jpeg_why(p);
            if (why) printf("%s: %s\n", p, why);
            CHECK(!why);
        }
        at += strcspn(at, ",]");
        if (*at++ == ']') { n++; break; }
    }
    CHECK(n == BG_OURS_COUNT + 1);
    static const char *const UNKNOWN[] = { "", "DJI picture", "tinkerglass", "Contours", "plain" };
    for (size_t i = 0; i < sizeof UNKNOWN / sizeof *UNKNOWN; i++) CHECK(bg_decide(UNKNOWN[i], 1) == bg_decide(home_default, 0));
    CHECK(bg_decide("My picture", 0) == BG_PLAIN);
}

static void background_checks(void) {
    CHECK(gets_like("last-light"));                     /* nobody has chosen: what Home shows then */
    for (int i = 0; i < BG_OURS_COUNT; i++) {
        char line[100];
        snprintf(line, sizeof line, "background=%s\n", BG_OURS[i].name);
        choose(line);
        CHECK(gets_like(BG_OURS[i].slug) && says("background=ok\n"));
    }
    choose(""); reloads = 0;
    put("background.conf", "picture=Aurora\n"); background_changed();
    CHECK(gets_like("aurora") && reloads == 1);         /* chosen before Home had it */
    put("background.conf", "picture=DJI picture\n"); background_changed();
    CHECK(gets_like("last-light") && reloads == 2);     /* no choice any more: Home shows its default */
    choose("background=Stars\n");
    CHECK(gets_like("stars") && reloads == 3);
    background_changed();
    CHECK(reloads == 3);                                /* nothing new */
    choose("background=My picture\n");
    CHECK(gets_like("plain"));                          /* there is none */
    put_picture(THEN, "aurora", 0, "", 0, 0); background_changed();
    CHECK(gets_like("aurora"));
    put_picture(MINE, "stars", 0, "", 0, 0); background_changed();
    CHECK(gets_like("stars"));                          /* Home's own one before that */
    put_picture(MINE, "aurora", 0, "", 0, 0);
    CHECK(gets_like("plain"));                          /* another one, and nobody has looked at it yet */
    const int before = reloads; background_changed();
    CHECK(gets_like("aurora") && reloads == before + 1);
    own_picture_checks();
    take_away(MINE); take_away(THEN);
    CHECK(gets_like("plain"));                          /* gone, before anybody said so */
    choose("background=Contours\n"); background_changed();
    CHECK(gets_like("last-light"));                     /* Home has it no more */
    choose("background=Aurora\n");
    take_away("files-home/assets/aurora.jpg");
    CHECK(gets_like("plain"));
    background_changed();
    CHECK(gets_like("plain") && says("background=its file is missing\n"));
    CHECK(saver(1, "plain-wide") && saver(2, NULL) && saver(3, NULL));      /* the whale only: the others are DJI's */
    take_away("files-home/assets/plain.jpg"); take_away("files-home/assets/plain-wide.jpg");
    CHECK(gets(NULL) && saver(1, NULL));                /* nothing of ours is left: DJI's, there is none on this computer */
    background_changed();
    CHECK(gets(NULL));
    char p[300];
    snprintf(p, sizeof p, "%s/new", dir);
    const int fd = open(p, O_CREAT | O_WRONLY, 0640);   /* everything else is as it was */
    struct stat st;
    CHECK(fd >= 0 && close(fd) == 0 && stat(p, &st) == 0 && (st.st_mode & 0777) == 0640);
}

/* The sheet DJI's UI is given for one of its own: 1: DJI's, 0: ours. By its name, as DJI's library has it */
static int djis(const char *name) {
    const void *sheet = dlsym(RTLD_NEXT, name);
    EwLoadResource(sheet ? sheet : name, NULL);
    return last_res == (sheet ? sheet : name);
}

static void osd_checks(void) {
    int view;
    choose("background=DJI picture\n");
    CHECK(djis("MxDisplayPortBFHDFont") && djis("MxDisplayPortINAVHDFont"));
    DuDisplayPortView_onConfigChanged(&view);
    const int before = views;
    choose("bf_font=clarity\n");
    CHECK(!djis("MxDisplayPortBFHDFont") && !djis("MxDisplayPortBFAutoFont") && djis("MxDisplayPortINAVHDFont") && views == before + 1);
    choose("bf_font=dji\ninav_font=inav\n");
    CHECK(djis("MxDisplayPortBFHDFont") && !djis("MxDisplayPortINAVHDFont") && !djis("MxDisplayPortINAVAutoFont"));
    font_lines = 0;
    choose("bf_font=uploaded\n");
    CHECK(djis("MxDisplayPortBFHDFont"));                 /* there is none */
    CHECK(font_lines == 2);                               /* why, and that it is DJI's */
    for (int i = 0; i < 20; i++) osd_fonts_changed();     /* any setting of Home's: the goggles' log had both lines each second */
    CHECK(font_lines == 2);
    choose("bf_font=bold\n");
    CHECK(font_lines == 4);
    osd_fonts_changed();
    CHECK(font_lines == 4);
    choose("bf_font=uploaded\n");                         /* chosen again: said again */
    CHECK(font_lines == 6 && djis("MxDisplayPortBFHDFont"));
    put("data-osd_fonts/osd_fonts-bf.dpf", "DPF1 but broken, and long enough to have a header, which is 72 bytes ................"); osd_fonts_changed();
    CHECK(djis("MxDisplayPortBFHDFont"));
    char cmd[700];
    snprintf(cmd, sizeof cmd, "cp '%s/files-home/assets/bf-bold.dpf' '%s/data-osd_fonts/osd_fonts-bf.dpf'", dir, dir);
    CHECK(system(cmd) == 0);
    osd_fonts_changed();
    CHECK(!djis("MxDisplayPortBFHDFont"));                /* the user's own, where tinkerglass's part had it */
    choose("bf_font=large\n");
    take_away("files-home/assets/bf-large.dpf"); osd_fonts_changed();
    CHECK(djis("MxDisplayPortBFHDFont"));
    CHECK(djis("something else"));
    /* Memory: a font that DJI's UI never had is given back, one that it had stays, and the page is told */
    choose("bf_font=vision\n"); choose("bf_font=default\n");
    CHECK(says("bf_kept=127\n"));                       /* clarity and bold, shown above */
    CHECK(!djis("MxDisplayPortBFHDFont"));
    choose("bf_font=digital\n");
    CHECK(says("bf_kept=184\n") && says("inav_kept=639\n") && says("bf_font=ok\n"));
    /* Larger than mod.json allows */
    choose("bf_font=uploaded\n");
    CHECK(!djis("MxDisplayPortBFHDFont"));
    snprintf(cmd, sizeof cmd, "head -c 1048577 /dev/zero >> '%s/data-osd_fonts/osd_fonts-bf.dpf'", dir);
    CHECK(system(cmd) == 0);
    osd_fonts_changed();
    CHECK(djis("MxDisplayPortBFHDFont") && says("bf_font=its file is missing, damaged or too large\n"));
}

/* Letters larger than any of DJI's own */
static void size_checks(void) {
    static unsigned char b[200000];
    ofa_face face[OFA_FACES];
    char p[400];
    snprintf(p, sizeof p, "%s/files-home/assets/goggles-inav.ofa", dir);
    FILE *f = fopen(p, "r");
    const size_t n = f ? fread(b, 1, sizeof b, f) : 0;
    if (f) fclose(f);
    ofa_glyph g;
    CHECK(n && ofa_parse(b, n, face) == 0 && ofa_find(&face[0], 0x38, &g) && g.w);
    for (int i = 0; i < OFA_FACES; i++) for (int k = 0; k < 2; k++) {
        unsigned char *side = b + (face[i].rec - b) + 6 + k, was = *side;
        *side = OFA_LARGEST[i][k];
        side[k ? -1 : 1] = side[k ? -1 : 1] > 4 ? 4 : side[k ? -1 : 1];
        const int fits = ofa_parse(b, n, face) == 0;
        *side = (unsigned char)(OFA_LARGEST[i][k] + 1);
        CHECK(fits && ofa_parse(b, n, face) != 0);
        *side = was;
    }
}

static void readout_checks(void) {
    static struct { unsigned magic; char pad[60]; const char *name; } face = { .magic = 0x666e7464u, .name = "DuFontOSDFontSize32" };
    int ox, oy, w, h, advance;
    CHECK(sizeof face >= 0x48 && (const char *)&face.name - (const char *)&face == 0x40);
    void *f = (void *)EwFntOpen(&face);
    CHECK(EwFntGetGlyphMetrics(f, '8', &ox, &oy, &w, &h, &advance) && advance == 12 && h != 20);       /* our shape, DJI's width */
    unsigned char dot[200 * 200] = { 0 };
    struct { void *p; int x, y; void *q; int a, b; const unsigned *c; } to = { dot, 1, 200, NULL, 0, 0, NULL };
    CHECK(EwFntLoadGlyph(f, '8', &to) == 1 && memchr(dot, 0xff, sizeof dot));
    CHECK(EwFntLoadGlyph(f, 0x4e00, &to) == 7);         /* a letter it does not have: DJI's */
}

int main(int argc, char **argv) {
    static tg_host host;
    if (argc < 4) return 2;
    snprintf(dir, sizeof dir, "%s", argv[1]);
    host.cfg_get = cfg_get; host.path = path; host.log = logs; host.service_get = service;
    choice_checks(argv[2]);
    char cmd[900];
    snprintf(cmd, sizeof cmd, "cd '%s' && mkdir data-home data-background data-osd_fonts files-home files-background files-osd_fonts && cp -R '%s' files-home/assets && ln -s '%s' files-background/background.so && ln -s '%s' files-osd_fonts/osd_fonts.so", dir, argv[2], argv[3], argv[3]);
    if (system(cmd) != 0) return 2;
    void *lib = argc > 4 ? dlopen(argv[3], RTLD_NOW) : NULL;
    put("home.conf", argc > 4 ? "background=Stars\nbf_font=bold\ngoggles_font=inav\n" : "");
    put("osd_fonts.conf", "goggles_font=atkinson\n");
    background_init(&host);
    osd_fonts_init(&host);
    if (lib) { background_changed(); osd_fonts_changed(); CHECK(gets("theirs") && says("background=other\n") && says("bf_font=other\n")); CHECK(djis("MxDisplayPortBFHDFont") && !reloads); }       /* that part is there: ours keeps still */
    else { background_checks(); size_checks(); readout_checks(); osd_checks(); }
    printf("given: %d checks, %d failed\n", all_checks, bad);
    return bad != 0;
}
