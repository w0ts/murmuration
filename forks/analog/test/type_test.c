// SPDX-License-Identifier: AGPL-3.0-or-later
/* The aircraft type that DJI's ProductManager gives its UI, with the real stock_ui.c in front of a made-up libapp_util.so (-DDJIS_LIBRARY),
 * which calls its own function as DJI's does: through its PLT.   type_test <its own folder> [other]
 * other: with a library whose function has another name (-DOTHER) */
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* DJI's object: the last type is at +12 */
typedef struct { int32_t other[3], last, more[4]; } product_manager;
long djis_asks(product_manager *m, int answer);
extern int djis_given, djis_calls;

#ifdef DJIS_LIBRARY
int djis_given, djis_calls;
#ifdef OTHER
#define PUSH _ZN14ProductManager5otherE16DJI_PRODUCT_CODE
#else
#define PUSH _ZN14ProductManager19pushProductCodeToEWE16DJI_PRODUCT_CODE
#endif
__attribute__((visibility("default"))) long PUSH(product_manager *m, int code) { (void)m; djis_given = code; djis_calls++; return 0x1234567890L; }
/* It asked the radio's stock service: 0 while a receiver of ours has the radio */
long djis_asks(product_manager *m, int answer) { djis_given = -1; return PUSH(m, answer); }
#else
#define RADIO_ROOT "root"
#define RADIO_HOME_DIR "root/home"
#include "../stock_ui.c"
#include <stdarg.h>
#include <stdlib.h>

int record_runs(void) { return 0; }
int record_press(int trigger, int long_press) { (void)trigger; (void)long_press; return 0; }
int request_digital(void) { return 0; }

static int g_said, g_warned, fails;
static void t_log(char level, const char *component, const char *fmt, ...) { (void)component; g_warned += level == TG_WARN; g_said += strstr(fmt, "aircraft type") != NULL; }
static const tg_host HOST = { .mod_id = "analog", .log = t_log };
#define CHECK(c, msg) do { if (!(c)) { printf("FAIL: %s (given %d)\n", msg, djis_given); fails++; } } while (0)

static void want(const char *source)
{
    static unsigned seq;
    char boot[64];
    radio_want w = { .seq = ++seq, .mhz = 5806 };
    snprintf(w.source, sizeof w.source, "%s", source);
    snprintf(w.channel, sizeof w.channel, "R5");
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (radio_want_store(RADIO_ROOT "/" RADIO_WANT_FILE, boot, &w) != 0) { perror("want"); exit(1); }
}
static int gives(product_manager *m, int answer) { (void)djis_asks(m, answer); return djis_given; }

int main(int argc, char **argv)
{
    if (argc < 2 || chdir(argv[1]) != 0 || system("rm -rf root; mkdir -p root/run/radio root/home") != 0) return 2;
    product_manager m = { .last = 141 };

    want("analog");
    CHECK(gives(&m, 0) == 0, "a firmware that is not known: nothing is changed");
    Dl_info of = { 0 };
    void *const first = dlsym(RTLD_DEFAULT, PUSH_CODE);
    CHECK(!first || (dladdr(first, &of) && strstr(of.dli_fname, DT_APP_UTIL)), "nor is anything of ours in the way: DJI's name is DJI's alone");
    stock_ui_code_start(&HOST);
    if (argc == 3) {
        const int calls = djis_calls;
        CHECK(!first && g_warned == 1, "DJI's function has another name: said");
        CHECK(gives(&m, 0) == 0 && gives(&m, 140) == 140 && djis_calls == calls + 2, "and the UI gets every type, as without us");
        if (!fails) puts("ok");
        return fails != 0;
    }
    CHECK(g_warned == 0 && g_push_real, "its slot is taken over");
    stock_ui_code_start(&HOST);

    want(RADIO_NONE);
    CHECK(gives(&m, 0) == 0, "digital: no type stays none");
    CHECK(gives(&m, 140) == 140, "digital: a type passes");
    want("raven");
    CHECK(gives(&m, 0) == 0, "another receiver: not ours to say");

    want("analog");
    const long back = djis_asks(&m, 0);
    CHECK(djis_given == 141, "chosen on Home, before its service runs: the last type");
    CHECK(back == 0x1234567890L, "what DJI's function answers comes back whole");
    CHECK(g_said == 1 && gives(&m, 0) == 141 && g_said == 1, "it asks ten times: said once");
    CHECK(gives(&m, 140) == 140, "a type the stock service gave always passes");

    want(RADIO_NONE);
    g_on = 1;
    CHECK(gives(&m, 0) == 141, "Analog has the radio, or is about to without Home");
    m.last = 0;
    CHECK(gives(&m, 0) == 0, "goggles that never had an aircraft: none");
    m.last = -5;
    CHECK(gives(&m, 0) == 0, "no type at all");
    m.last = 0x7f123456;
    CHECK(gives(&m, 0) == 0, "half a pointer is no type");
    CHECK(gives(NULL, 0) == 0, "no object: nothing is read");
    if (!fails) puts("ok");
    return fails != 0;
}
#endif
