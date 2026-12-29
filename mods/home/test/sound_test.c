/* sound.c with a made-up DJI: what is played, whose choice counts, and that only one of two acts */
#include <dlfcn.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "sound.h"

extern char heard[];
int buzzer_play(unsigned int id, const char *wav, bool sync, unsigned int count);
int buzzer_stop(unsigned int id);
int gs_buzzer_playback(void *b, unsigned int hz, unsigned int duty, int ms);

static int bad, all_checks;
#define CHECK(x) do { all_checks++; if (!(x)) { bad++; printf("line %d: %s (heard: %s)\n", __LINE__, #x, heard); } } while (0)
static char dir[200];

static void put(const char *name, const char *text) {
    char p[300];
    snprintf(p, sizeof p, "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    if (!f || fputs(text, f) < 0 || fclose(f) != 0) exit(2);
}
static const char *full(const char *name) { static char p[300]; snprintf(p, sizeof p, "%s/%s", dir, name); return p; }
static int cfg_get(const char *mod, const char *key, char *out, int n) {       /* as tinkerglass: what is stored, else Home's default */
    char p[300], line[100];
    snprintf(p, sizeof p, "%s/%s.conf", dir, mod ? mod : "home");
    FILE *f = fopen(p, "r");
    const size_t len = strlen(key);
    int found = 0;
    while (f && !found && fgets(line, sizeof line, f)) if (!strncmp(line, key, len) && line[len] == '=') { found = 1; line[strcspn(line, "\n")] = 0; snprintf(out, (size_t)n, "%s", line + len + 1); }
    if (f) fclose(f);
    if (!found && mod) return -1;
    if (!found) snprintf(out, (size_t)n, "%s", !strcmp(key, "sound") ? "Wood" : !strcmp(key, "volume") ? "50" : !strcmp(key, "start_sound") ? "Off" : "0");
    return (int)strlen(out);
}
static int path(int kind, const char *mod, char *out, int n) {
    return kind == TG_PATH_KIND_CONFIG ? snprintf(out, (size_t)n, "%s/home.conf", dir) : snprintf(out, (size_t)n, "%s/%s", dir, mod ? mod : "home");
}
static void logs(char level, const char *mod, const char *fmt, ...) { (void)level; (void)mod; (void)fmt; }

static const char *press(const char *wav, unsigned count) { heard[0] = 0; buzzer_play(1, wav, false, count); usleep(150000); return heard; }
/* DJI asks for a sound that repeats, as its battery sign does */
static const char *loop(unsigned id, const char *wav, unsigned every, unsigned ms) { heard[0] = 0; buzzer_play(id, wav, true, every); usleep(ms * 1000); return heard; }
static const char *beep(void) { heard[0] = 0; gs_buzzer_playback(NULL, 2730, 8, 20); return heard; }

int main(int argc, char **argv) {
    static tg_host host;
    if (argc < 4) return 2;
    snprintf(dir, sizeof dir, "%s", argv[1]);
    host.cfg_get = cfg_get;
    host.path = path;
    host.log = logs;
    if (!strcmp(argv[2], "other")) {            /* tinkerglass's own part is installed: ours keeps still */
        char p[300];
        snprintf(p, sizeof p, "%s/sounds", dir);
        mkdir(p, 0755);
        snprintf(p, sizeof p, "%s/sounds/sounds.so", dir);
        if (symlink(argv[3], p) != 0 || !dlopen(p, RTLD_NOW)) { printf("%s\n", dlerror()); return 2; }
        put("home.conf", "sound=Off\nall=1\n");
        sound_init(&host);
        sound_changed();
        CHECK(!strcmp(press("4-Back.wav", 0), "dji 0/0/0 "));
        CHECK(!strcmp(beep(), "note 2730/8/20 "));
        return bad != 0;
    }
    put("sounds.conf", "sound=Tick\nvolume=100\n");      /* chosen before Home had it */
    put("home.conf", "sound=Off\nvolume=50\nall=1\n");
    sound_init(&host);
    CHECK(!strcmp(beep(), "note 2730/8/20 "));          /* nobody asked for it: it may be the battery */
    press("11-StartRecording.wav", 0);
    CHECK(!beep()[0]);                                  /* surely not the battery: silent */
    press("something-new.wav", 0);
    CHECK(!strcmp(beep(), "note 2730/8/20 "));          /* not known: heard */
    if (unlink(full("home.conf")) != 0) return 2;
    sound_changed(); usleep(100000);
    CHECK(!strcmp(press("2-ButtonAndSelectBox.wav", 0), "own 3800/3/6 "));
    CHECK(!strcmp(press("18-WarnLowPower.wav", 0), "dji 0/0/0 "));
    CHECK(!strcmp(press("2-ButtonAndSelectBox.wav", 3), "dji 3/0/0 "));      /* one that repeats: only DJI can stop it */
    CHECK(!strcmp(beep(), "note 2730/8/20 "));          /* DJI's notes as they are */
    heard[0] = 0; put("home.conf", "sound=Chime\n"); sound_changed(); usleep(200000);
    CHECK(!strcmp(heard, "own 2637/8/30 own 3520/8/45 "));      /* heard at once; the old volume still counts */
    put("home.conf", "sound=Off\nvolume=50\nall=0\n"); sound_changed();
    CHECK(!press("4-Back.wav", 0)[0]);
    CHECK(!strcmp(press("18-WarnLowPower.wav", 0), "dji 0/0/0 ") && !strcmp(beep(), "note 2730/8/20 "));       /* a warning is heard */
    put("home.conf", "sound=Off\nvolume=50\nall=1\n"); sound_changed();
    press("11-StartRecording.wav", 0);
    CHECK(!strcmp(loop(9, "18-WarnLowPower.wav", 10000, 100), "dji 10000/0/0 ") && !strcmp(beep(), "note 2730/8/20 "));
    press("12-StopRecording.wav", 0);
    CHECK(!strcmp(beep(), "note 2730/8/20 "));          /* it may be either: heard */
    heard[0] = 0;
    CHECK(buzzer_stop(9) == 1 && !strcmp(heard, "stop 9/0/0 "));
    CHECK(!strcmp(beep(), "note 2730/8/20 "));          /* one may still be on its way */
    put("home.conf", "sound=Wood\nvolume=10\nall=1\n"); sound_changed(); usleep(200000);
    CHECK(!strcmp(beep(), "note 2730/8/20 "));          /* never quieter than DJI has it */
    put("home.conf", "sound=Wood\nvolume=200\nall=1\n"); sound_changed(); usleep(200000);
    CHECK(!strcmp(beep(), "note 2730/17/20 "));
    /* DJI asks, and no note comes: Home makes it, as often as DJI asked, until DJI stops it */
    put("home.conf", "sound=Off\nvolume=10\nall=1\n"); sound_changed();
#define LOW "effect 0/0/0 own 3100/8/120 own 2730/8/120 own 2300/8/200 "
    CHECK(!strcmp(loop(4, "18-WarnLowPower.wav", 3000, 1000), "dji 3000/0/0 "));
    CHECK(!strcmp((usleep(1200000), heard), "dji 3000/0/0 " LOW));
    CHECK(!strcmp((usleep(3000000), heard), "dji 3000/0/0 " LOW LOW));
    buzzer_stop(4);
    heard[0] = 0;
    CHECK(!(usleep(3500000), heard)[0]);
    put("home.conf", "sound=Tick\nvolume=100\n"); sound_changed(); usleep(100000);
    loop(6, "18-WarnLowPower.wav", 9000, 0);            /* buttons all the time: the warning comes all the same */
    for (int i = 0; i < 1000; i++) { buzzer_play(1, "15-MoveFocus.wav", false, 0); usleep(2000); }
    CHECK(strstr(heard, LOW));
    buzzer_stop(6); usleep(300000);
    loop(5, "18-WarnLowPower.wav", 9000, 300);          /* a note comes: DJI makes it itself */
    CHECK(!strcmp(beep(), "note 2730/8/20 ") && !strcmp((usleep(2000000), heard), "note 2730/8/20 "));
    buzzer_stop(5);
    put("home.conf", "sound=Original\nvolume=100\nall=0\n"); sound_changed(); usleep(100000);
    CHECK(!strcmp(press("4-Back.wav", 0), "dji 0/0/0 "));
    /* Home's own: a start sound and a recording beep, off until chosen, never louder than DJI's click */
    heard[0] = 0; sound_started(); usleep(100000);
    CHECK(!heard[0]);
    CHECK(!strcmp(press("12-StopRecording.wav", 0), "dji 0/0/0 "));
#define TWO "own 2637/8/90 own 3520/8/160 "
    heard[0] = 0; put("home.conf", "sound=Original\nvolume=100\nstart_sound=Two notes\n"); sound_changed(); usleep(200000);
    CHECK(!strcmp(heard, TWO));                         /* heard when it is chosen */
    heard[0] = 0; sound_changed(); usleep(100000);
    CHECK(!heard[0]);
    sound_started(); usleep(200000);
    CHECK(!strcmp(heard, TWO));
    put("home.conf", "sound=Wood\nvolume=200\nstart_sound=Two notes\n"); sound_changed(); usleep(200000);
    heard[0] = 0; sound_started(); usleep(200000);
    CHECK(!strcmp(heard, TWO));                         /* not louder at 200 % */
#define ENDS "own 3520/8/60 own 2637/8/90 own 2637/8/90 "
    put("home.conf", "sound=Off\nvolume=20\nrecord_beep=1\n"); sound_changed(); usleep(300000);
    CHECK(!strcmp((press("12-StopRecording.wav", 0), usleep(150000), heard), ENDS));         /* one beep, not DJI's too */
    CHECK(!strcmp(press("11-StartRecording.wav", 0), "own 2637/8/60 own 3520/8/90 "));
    put("home.conf", "sound=Off\nvolume=20\nrecord_beep=1\nall=1\n"); sound_changed(); usleep(300000);
    CHECK(!press("12-StopRecording.wav", 0)[0]);
    CHECK(!strcmp(press("18-WarnLowPower.wav", 0), "dji 0/0/0 "));
    put("home.conf", "sound=nonsense\nvolume=-3\n"); sound_changed(); usleep(100000);
    CHECK(press("4-Back.wav", 0)[0]);
    printf("sound: %d checks, %d failed\n", all_checks, bad);
    return bad != 0;
}
