// SPDX-License-Identifier: AGPL-3.0-or-later
/* A whole load of the radio (view/load.c) against a made-up one: which parts it is sent, in which order, whole, and that a quick
 * load that fails is followed by the one of before. In the current directory, which is the test's own. */
#include <pthread.h>
#include <pty.h>
#include <sys/stat.h>
#include "tg_contract.h"
#undef TG_PATH_RADIO_RESET
#undef TG_PATH_RADIO_POWER_1
#undef TG_PATH_RADIO_POWER_2
#undef TG_PATH_RADIO_CONSOLE
#undef TG_PATH_RADIO_FIRMWARE
#undef TG_PATH_RADIO_FIRMWARE_SET
#undef TG_PATH_RADIO_CALIBRATION
#undef TG_PATH_USB_SYSFS
#undef TG_PATH_USB_NODES
#define TG_PATH_RADIO_RESET        "reset"
#define TG_PATH_RADIO_POWER_1      "power1"
#define TG_PATH_RADIO_POWER_2      "power2"
#define TG_PATH_RADIO_CONSOLE      "console"
#define TG_PATH_RADIO_FIRMWARE     "fw"
#define TG_PATH_RADIO_FIRMWARE_SET "set"
#define TG_PATH_RADIO_CALIBRATION  "cali"
#define TG_PATH_USB_SYSFS          "usb"
#define TG_PATH_USB_NODES          "node"
#define STEP_FILE                  "service.step"
#include <sys/ioctl.h>
static int radio_ioctl(int fd, unsigned long what, void *arg);
#define ioctl(fd, what, arg) radio_ioctl(fd, what, arg)
#include "../view/load.c"
#undef ioctl

static int failed;
#define CHECK(c) do { if (!(c)) { printf("line %d: %s\n", __LINE__, #c); failed = 1; } } while (0)

static uint64_t g_ahead;                /* us by which the loader's clock is ahead: what a wait would have taken */
uint64_t now_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u + g_ahead;
}
int radio_park(int wait_ms, const volatile int *stop) { (void)wait_ms; (void)stop; return 0; }
/* At the very end of a load: all is well, the tables never come, or the radio is silent and each look at it takes 150 ms */
static enum { WELL, NO_TABLES, SILENT } g_end;
static uint64_t g_first, g_last;        /* the first look for the tables, and the end of the last one */
int radio_ready(void) {
    if (!g_first) g_first = now_us();
    if (g_end == SILENT) g_ahead += 150000;
    g_last = now_us();
    return g_end == WELL;
}
int radio_hooked(void) { return g_end != SILENT; }

static char g_prop[8] = "running";
int __system_property_set(const char *k, const char *v) { (void)k; strcpy(g_prop, *v == '1' ? "running" : "stopped"); return 0; }
int __system_property_get(const char *k, char *v) { (void)k; strcpy(v, g_prop); return (int)strlen(v); }

static void put(const char *path, const void *b, size_t n) {
    FILE *f = fopen(path, "wb");
    CHECK(f && fwrite(b, 1, n, f) == n);
    if (f) fclose(f);
}

/* ---- the made-up radio ---- */
typedef struct { uint32_t at, v; } word;
static struct {
    word w[512]; unsigned words;                        /* its memory, as far as it was seeded or written */
    uint8_t *down; size_t want, got;                    /* what it is being sent */
    char reply[16]; int said_rom;                       /* the next answer on USB; steps of the ROM's own loader */
    char parts[1024]; unsigned starts;                  /* what was sent, in order; "mb ... 0x06" since the last reset */
    size_t most, room;                                  /* the longest piece; longer ones the kernel has no room for */
    const char *refuse; int refused, whole;
} D;

static uint32_t *mem(uint32_t at) {
    for (unsigned i = 0; i < D.words; i++) if (D.w[i].at == at) return &D.w[i].v;
    CHECK(D.words < 512);
    D.w[D.words] = (word){ at, 0 };
    return &D.w[D.words++].v;
}
static void seed(const uint32_t *at, const uint32_t *v, size_t n) { for (size_t i = 0; i < n; i++) *mem(at[i]) = v[i]; }

static void device(const char *vendor, const char *product) {
    put("usb/1-1/idVendor", vendor, 4);
    put("usb/1-1/idProduct", product, 4);
}

static void stock(void) {
    D.words = 0; D.starts = 0; D.said_rom = 0; D.most = 0; D.parts[0] = 0; D.whole = 1; D.want = D.got = 0;
    *mem(START_SLOT) = START_WORD;
    seed(BAND_ADDR, BAND_STOCK, BANDS);
#if TG_CAL_QUICK_DC_AT
    *mem(TG_CAL_QUICK_DC_AT) = TG_CAL_QUICK_DC_STOCK;
#endif
    *mem(TG_CP_IDLE_AT) = TG_CP_IDLE_ORIG;
    if (TG_CP_IDLE2_AT) *mem(TG_CP_IDLE2_AT) = TG_CP_IDLE2_ORIG;
#if TG_FOUR_ENABLE
    static const uint32_t at[] = TG_FOUR_AT, was[] = TG_FOUR_STOCK;
    seed(at, was, TG_FOUR_AT_COUNT);
    *mem(TG_FOUR_ENTRY_AT) = TG_FOUR_ENTRY_STOCK;
#endif
#if TG_SEIZE_ENABLE
    static const uint32_t gate[] = TG_SEIZE_HOOK_STOCK;
    for (uint32_t i = 0; i < TG_SEIZE_HOOK_STOCK_COUNT; i++) *mem(TG_SEIZE_HOOK_AT + i * 4u) = gate[i];
#endif
#if TG_TUNE_LAYOUT == 2
    *mem(TG_TUNE_OPEN_AT) = TG_TUNE_OPEN_STOCK;
    *mem(TG_TUNE_HOLD_AT) = TG_TUNE_HOLD_STOCK;
#endif
    device("2ca3", "0040");
}

static const char *file_of(const char *part) {
    for (size_t i = 0; i < sizeof STAGE / sizeof *STAGE; i++) if (!strcmp(STAGE[i].part, part)) return STAGE[i].file;
    return "";
}

static void flashed(const char *part) {
    size_t n;
    uint8_t *b = slurp(file_of(part), 0xfffff, &n);
    if (!b || n != D.got || memcmp(b, D.down, n)) D.whole = 0;
    free(b);
    strcat(D.parts, strrchr(part, '-') + 1);
    strcat(D.parts, " ");
    strcpy(D.reply, "OKAY");
    if (D.refuse && !strcmp(D.refuse, part)) { D.refuse = NULL; D.refused++; strcpy(D.reply, "FAILno"); return; }
    if (D.starts && strcmp(part, "modem-sparrow-ap")) device("2ca3", "1020");
}

static int said(const uint8_t *b, unsigned n) {
    char c[96];
    if (D.said_rom < 3) { strcpy(D.reply, D.said_rom == 0 ? "D" : D.said_rom == 1 ? "J" : "I"); D.said_rom++; return (int)n; }
    if (D.got < D.want) {
        if (n > D.room) { errno = ENOMEM; return -1; }
        CHECK(D.got + n <= D.want);
        memcpy(D.down + D.got, b, n);
        D.got += n;
        if (n > D.most) D.most = n;
        if (D.got == D.want) strcpy(D.reply, "OKAY");
        return (int)n;
    }
    snprintf(c, sizeof c, "%.*s", (int)n, (const char *)b);
    if (!strncmp(c, "download:", 9)) {
        D.want = strtoul(c + 9, NULL, 16);
        D.got = 0;
        free(D.down);
        D.down = calloc(1, D.want + 0x1000);
        strcpy(D.reply, "DATA");
    } else if (!strncmp(c, "flash:", 6)) flashed(c + 6);
    else CHECK(!"known to the boot loader");
    return (int)n;
}

static int radio_ioctl(int fd, unsigned long what, void *arg) {
    (void)fd;
    if (what == USBDEVFS_CLAIMINTERFACE) return 0;
    struct usbdevfs_bulktransfer *t = arg;
    CHECK(what == USBDEVFS_BULK);
    if (t->ep == 0x01) return said(t->data, t->len);
    const int n = (int)strlen(D.reply);
    memcpy(t->data, D.reply, (size_t)n);
    D.reply[0] = 0;
    if (D.said_rom == 3 && *(char *)t->data == 'I') { device("18d1", "d00d"); return 1; }
    return n;
}

/* Its console: the echo, the answer, the prompt */
static void *console_task(void *arg) {
    const int fd = *(int *)arg;
    char c[96], o[256];
    size_t n = 0;
    while (read(fd, c + n, 1) == 1) {
        if (c[n] != '\r') { if (n < sizeof c - 2) n++; continue; }
        c[n] = 0;
        n = 0;
        unsigned at, v, len;
        int k = snprintf(o, sizeof o, "%s\r\n", c);
        if (sscanf(c, "dw 0x%x %u", &at, &len) == 2) k += snprintf(o + k, sizeof o - (size_t)k, "0x%08x: %08x |....|\r\n", at, *mem(at));
        else if (sscanf(c, "mw 0x%x 0x%x", &at, &v) == 2) *mem(at) = v;
        else if (sscanf(c, "mc 0x%x 0x%x 0x%x", &v, &at, &len) == 3) {
            CHECK(v == DOWNLOAD && len <= D.want + 0x1000);
            for (uint32_t i = 0; i + 4 <= D.want && D.words < 500; i += 4) {       /* only what is asked for later */
                uint32_t w;
                memcpy(&w, D.down + i, 4);
                if (w) *mem(at + i) = w;
            }
        } else if (sscanf(c, "mb 0x%x 0x%x", &at, &v) == 2) D.starts += v == 0x06;
        k += snprintf(o + k, sizeof o - (size_t)k, "] ");
        if (write(fd, o, (size_t)k) != k) break;
    }
    return NULL;
}

/* Zeros but for the words that the loader looks at after its copy: its memory above holds only those */
static void hook_file(const char *path, size_t n, size_t step) {
    uint8_t *b = calloc(1, n);
    for (size_t i = 0; i + 4 <= n; i += step) { const uint32_t w = 0xa5000001u + (uint32_t)i; memcpy(b + i, &w, 4); }
    put(path, b, n);
    free(b);
}

static void files(void) {
    static uint8_t b[300000];
    static const char *const dir[] = { "fw", "set", "cali", "usb", "usb/1-1", "node", "node/001" };
    for (size_t i = 0; i < sizeof dir / sizeof *dir; i++) CHECK(mkdir(dir[i], 0755) == 0);
    for (size_t i = 0; i < sizeof STAGE / sizeof *STAGE; i++) {
        for (size_t k = 0; k < sizeof b; k++) b[k] = (uint8_t)(k * 31u + (k >> 8) * 7u + i);
        put(STAGE[i].file, b, strstr(STAGE[i].file, "bootarea") ? 100000 : 20000 + i * 20011);
    }
    put("reset", "1", 1);
    put("usb/1-1/busnum", "1", 1);
    put("usb/1-1/devnum", "2", 1);
    put("node/001/002", "", 0);
    hook_file("radio_hook.bin", 4096, 512);
    hook_file("cp_hook.bin", 2048, 512);
}

#define FIRST "pub_key scp info amt pwr cpnvram rfnvram ipc "
#define OLD   FIRST "dsp l1c cp ap dsp "
#define NEW   FIRST "l1c cp ap dsp "

static void loads(int quick, size_t room, const char *order, size_t most) {
    static const volatile int stop = 0;
    stock();
    g_quick = quick;
    D.room = room;
    CHECK(radio_load("./radio_hook.bin", &stop) == 0);
    CHECK(!strcmp(D.parts, order));
    CHECK(D.whole && D.most == most && g_quick == quick);
    CHECK(*mem(START_SLOT) == (HOOK_AT | 1) && *mem(TG_CP_IDLE_AT) == TG_CP_IDLE_OURS);
    for (size_t i = 0; i < BANDS; i++) CHECK(*mem(BAND_ADDR[i]) == BAND_OURS[i]);
    if (failed) printf("  quick %d, room %zu: %s, pieces of %zu\n", quick, room, D.parts, D.most);
}

/* Gives up after 5 s and the look under way, not after a number of looks. Silent: failed, and the next load is the way of before.
 * Without tables, but with a hook that answers: good enough, as ever */
static void ends(int quick, int how) {
    static const volatile int stop = 0;
    stock();
    g_quick = quick; g_end = how; g_first = 0; D.room = 1u << 20;
    const int r = radio_load("./radio_hook.bin", &stop);
    const uint64_t took_us = g_last - g_first;
    CHECK(r == (how == SILENT ? -1 : 0));
    CHECK(took_us > 4500000 && took_us < 5500000);
    CHECK(g_quick == (quick && how != SILENT));
    if (failed) printf("  quick %d, end %d: %d after %u ms\n", quick, how, r, (unsigned)(took_us / 1000u));
    g_end = WELL;
}

/* The hook of the second build brings its own image for the second core, never the other one (side_switch.h) */
static void pairs(void) {
    static const volatile int stop = 0;
    hook_file("radio_hook_side.bin", 4096, 512);
    stock(); g_quick = 1; D.room = 1u << 20;
    CHECK(radio_load("./radio_hook_side.bin", &stop) == 0 && *mem(TG_CP_IDLE_AT) == TG_CP_IDLE_ORIG);
    hook_file("cp_hook_side.bin", 2048, 512);
    CHECK(rename("cp_hook.bin", "cp_away") == 0);
    stock(); g_quick = 1;
    CHECK(radio_load("./radio_hook_side.bin", &stop) == 0 && *mem(TG_CP_IDLE_AT) == TG_CP_IDLE_OURS);
    CHECK(rename("cp_away", "cp_hook.bin") == 0);
}

int main(void) {
    int master, slave;
    pthread_t t;
    static const volatile int stop = 0;
    char name[64];
    CHECK(openpty(&master, &slave, name, NULL, NULL) == 0);
    struct termios raw;
    tcgetattr(slave, &raw);
    cfmakeraw(&raw);
    tcsetattr(slave, TCSANOW, &raw);
    CHECK(symlink(name, "console") == 0);
    pthread_create(&t, NULL, console_task, &master);
    files();
    const char *const quick = TG_LOAD_LAST_ONCE ? NEW : OLD;
    loads(1, 1u << 20, quick, 65536);
    loads(1, 20000, quick, 16384);              /* the kernel has no room for the large pieces */
    loads(0, 1u << 20, OLD, 16384);             /* the way of before */
    pairs();
    /* a quick load that fails: the next one is the way of before */
    stock();
    g_quick = 1; D.room = 1u << 20; D.refuse = "modem-sparrow-cp";
    CHECK(radio_load("./radio_hook.bin", &stop) < 0 && D.refused == 1 && !g_quick);
    CHECK(!strstr(D.parts, "ap ") && !D.starts);
    loads(0, 1u << 20, OLD, 16384);
    ends(1, SILENT);
    loads(g_quick, 1u << 20, OLD, 16384);       /* the next try */
    ends(0, SILENT);
    ends(1, NO_TABLES);
    puts(failed ? "load: FAILED" : "load: ok");
    return failed;
}
