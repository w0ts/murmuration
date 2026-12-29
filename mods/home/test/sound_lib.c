/* DJI's side of the buzzer, for sound_test.c: a library, as on the goggles, so that sound.c finds the real ones behind its own */
#include <stdbool.h>
#include <stdio.h>

char heard[65536];
static void note(const char *what, int a, int b, int c) { size_t n = 0; while (heard[n]) n++; snprintf(heard + n, sizeof heard - n, "%s %d/%d/%d ", what, a, b, c); }

int buzzer_play(unsigned int id, const char *wav, bool sync, unsigned int count) { (void)id; (void)wav; (void)sync; note("dji", (int)count, 0, 0); return 7; }
int gs_buzzer_playback(void *b, unsigned int hz, unsigned int duty, int ms) { (void)b; note("note", (int)hz, (int)duty, ms); return 0; }
int buzzer_stop(unsigned int id) { note("stop", (int)id, 0, 0); return 1; }
int _ZN13BuzzerManager10playEffectEPKc(void *b, const char *name) { (void)b; (void)name; note("effect", 0, 0, 0); return -1; }       /* not in buzzer.json */
void *_ZN13BuzzerManager11getInstanceEv(void) { return heard; }
int _ZN13BuzzerManager8playBackEiii(void *b, int hz, int duty, int ms) { (void)b; note("own", hz, duty, ms); return 0; }
