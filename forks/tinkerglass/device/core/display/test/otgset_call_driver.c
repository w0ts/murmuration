/* display.c's own otg_setting, cut out by the test: 100 s of rounds of 20 ms with a made-up UI. argv: taken, refused, rescue, no frame, no symbols, and
 * what is at the port: computer, unplugged (at 50 s), stuck, flaps, bound anew, unreadable, receiver, aircraft,
 * reloaded and session before (what is kept of a call before); the platform; the kernel's list of USB devices.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "../otgset.h"

#define TG_FILE_SESSION "session"
#define TG_FILE_RADIO_WANT "want"
#define TG_PATH_RUN "run"
#define TGC_PATH_MAX 512
#define TG_LOG(h, level, ...) (printf(__VA_ARGS__), puts(""))

#define TG_PLATFORM platform
#define TG_PATH_USB_SYSFS devices

static const char *what, *platform, *devices;
static volatile unsigned long g_frames;
static long now_ms;
static int calls, object;
static long first_call = -1;
static long mono_ms(void) { return now_ms; }
static int is(const char *word) { return !strcmp(what, word); }

/* the session is written a second after the UI's start */
static void run_file(const char *name, char *text, size_t n) {
    if (!strcmp(name, OTGSET_FILE)) { snprintf(text, n, "%s", is("reloaded") ? "b 5\n" : is("session before") ? "b 4\n" : ""); return; }
    if (!strcmp(name, TG_FILE_RADIO_WANT)) { snprintf(text, n, "%s", is("receiver") ? "receiver" : ""); return; }
    if (now_ms < 1000) text[0] = 0;
    else snprintf(text, n, "mode=start tgd=5 ui=%d partial=%d\n", (int)getpid(), is("rescue"));
}
static char kept[128];         /* run/display/otg_set */
static long tgc_read(const char *path, char *text, size_t n) {
    if (strcmp(path, "/sys/class/android_usb/android0/state")) return -1;
    const char *s = "DISCONNECTED\n";
    if (is("computer") || (is("unplugged") && now_ms < 50000)) s = "CONFIGURED\n";
    if (is("stuck")) s = "CONNECTED\n";
    if (is("flaps") && now_ms / 1000 % 4 == 3) s = "CONNECTED\n";
    if (is("bound anew") && now_ms / 1000 % 12 >= 10) s = "CONFIGURED\n";       /* 10 s without, again and again */
    if (is("unreadable")) return -1;
    return snprintf(text, n, "%s", s);
}
static int alone_wanted(const char *want, const char *boot) { return !strcmp(boot, "b") && !strcmp(want, "receiver"); }
enum { AIR_NONE, AIR_MAYBE };
static int air_now(void) { return is("aircraft") ? AIR_MAYBE : AIR_NONE; }
static void session_mark(char *out, size_t n, char *boot, size_t room, long tgd) { snprintf(boot, room, "b"); snprintf(out, n, "b %ld\n", tgd); }
static char *tgc_join(char *out, size_t n, const char *dir, const char *name) { snprintf(out, n, "%s/%s", dir, name); return out; }
static int tgc_write_str(const char *path, const char *text) { snprintf(kept, sizeof kept, "%s", text); return strcmp(path, "run/" OTGSET_FILE); }
static void *instance(void) { return &object; }
static int status(void *m, int st) { if (!calls++) first_call = now_ms; return m == &object && st == OTGSET_AVAILABLE && (is("taken") || is("unplugged") || is("session before")) ? 0 : -1; }
static void *tg_sym(const char *name) {
    if (is("no symbols")) return NULL;
    return !strcmp(name, OTGSET_SYM_INSTANCE) ? (void *)instance : !strcmp(name, OTGSET_SYM_STATUS) ? (void *)status : NULL;
}

#include OTG_SETTING

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    what = argv[1];
    platform = argv[2];
    devices = argv[3];
    for (; now_ms < 100000; now_ms += 20) {
        g_frames = is("no frame") ? 0 : (unsigned long)now_ms / 20;
        otg_setting();
    }
    printf("called %d\n", calls);
    if (kept[0]) printf("kept %s", kept);
    if (calls) printf("after %ld s\n", first_call / 1000);
    return 0;
}
