// SPDX-License-Identifier: AGPL-3.0-or-later
/* "On" lasts for one power-on, and nothing on flash says it (mode_now.h): an older Analog, installed, would start its receiver from it
 * after off and on. Without the home screen, with the real service (obey_service.c).   mode_now_test <that service> [folder]
 * Whatever analog.conf is at any step of a start or a stop goes to that folder, for an older Analog's own reader. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#define RADIO_ROOT "root"
#define RADIO_HOME_DIR "root/home"
#define MODE_BOOT_ID "boot"             /* below the test's directory: another text is another power-on */
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#define TG_ANALOG_TEST 1
static void step(void);
static int test_rename(const char *a, const char *b) { step(); const int r = rename(a, b); step(); return r; }
static int test_unlink(const char *a) { step(); const int r = unlink(a); step(); return r; }
static ssize_t test_write(int fd, const void *b, size_t n) { step(); const ssize_t r = write(fd, b, n); step(); return r; }
static ssize_t test_pwrite(int fd, const void *b, size_t n, off_t at) { step(); const ssize_t r = pwrite(fd, b, n, at); step(); return r; }
#define rename test_rename
#define unlink test_unlink
#define write test_write
#define pwrite test_pwrite
#include "../entry.c"
#undef rename
#undef unlink
#undef write
#undef pwrite
void power_watch_start(const tg_host *host, const char *analog_dir) { (void)host; (void)analog_dir; }
void power_watch_step(int analog, const char *status) { (void)analog; (void)status; }

static int g_fails, g_steps, g_said_on, g_watch;
static const char *g_keep;
#define CHECK(c) do { if (!(c)) { g_fails++; printf("FAIL %s:%d %s\n", __func__, __LINE__, #c); } } while (0)

int stock_ui_flying(void) { return 0; }
int stock_ui_analog(void) { return 0; }
int stock_ui_type_known(void) { return 1; }
void stock_ui_set(int analog, int connecting, int battery, const char *m) { (void)analog; (void)connecting; (void)battery; (void)m; }
void stock_ui_refuse_later(const char *why) { (void)why; }
int see_through_clear(void) { return SEE_THROUGH_GO; }
void see_through_share(const char *dir) { (void)dir; }
void see_through_step(void) {}
void see_through_runs(void) {}
void see_through_wait(int ms) { usleep((useconds_t)ms * 1000); }
void see_through_wait_or(int ms, int watch, int (*come)(void)) { (void)watch; if (!come()) see_through_wait(ms); }
int see_through_open(void) { return 0; }
int record_home(int analog, const char *status) { (void)analog; (void)status; return 0; }
int record_is_homes(void) { return 0; }
void record_end(int ms) { (void)ms; }
void record_auto(int on, const char *status) { (void)on; (void)status; }
void record_step(int analog, const char *status) { (void)analog; (void)status; }
void record_request(int ask) { (void)ask; }
int record_runs(void) { return 0; }
int record_press(int trigger, int long_press) { (void)trigger; (void)long_press; return 0; }
static void test_log(char level, const char *mod, const char *fmt, ...) { (void)level; (void)mod; (void)fmt; }
static int no_setting(const char *mod, const char *key, char *out, int n) { (void)mod; (void)key; (void)out; (void)n; return -1; }
static const tg_host HOST = { .log = test_log, .cfg_get = no_setting };

static void file(const char *path, const char *text) { FILE *f = fopen(path, "w"); if (!f || fputs(text, f) < 0 || fclose(f)) { perror(path); exit(1); } }
static int has(const char *path, const char *text) { char b[16384]; return read_file(path, b, sizeof b) > 0 && strstr(b, text) != NULL; }
static int there(const char *path) { return access(path, F_OK) == 0; }
#define ROUNDS(n) do { for (int i_ = 0; i_ < (n); i_++) { worker_round(); usleep(10000); } } while (0)
#define UNTIL(c) ({ int ok_ = 0; for (int i_ = 0; i_ < 1500 && !(ok_ = (c)); i_++) { worker_round(); usleep(10000); } ok_; })
#define R5 "locked=1\nband=R\nchannel=4\nfreq_mhz=5806\ntheme=Ember\n"

/* The power goes here: what would an older Analog read? */
static void step(void)
{
    char text[8192], to[300];
    if (!g_watch) return;
    g_steps++;
    if (read_file(g_conf, text, sizeof text) < 0) text[0] = 0;
    g_said_on += kv_int(text, "mode", 0) != 0;
    if (!g_keep) return;
    snprintf(to, sizeof to, "%s/%d-%04d", g_keep, (int)getpid(), g_steps);
    FILE *const f = fopen(to, "w");
    if (!f || fputs(text, f) < 0 || fclose(f)) { perror(to); exit(1); }
}
static void kill_service(void)
{
    const long pid = radio_unhang_holder(g_lock, strrchr(g_view, '/') + 1);     /* ours alone: another test may have one, too */
    CHECK(pid > 1);
    if (pid > 1) kill((pid_t)pid, SIGKILL);
    for (int i = 0; i < 2000 && service_runs(); i++) usleep(1000);
    unlink(g_status);
}
static void stop(void)                          /* an aircraft was chosen in DJI's list */
{
    file(g_leave, "");
    CHECK(UNTIL(!service_runs() && !there(g_radio) && !there(g_cmd)));
    CHECK(!files_is_on(g_conf) && !has(g_conf, "mode=1"));
}
/* The channel is tuned at once: the entry in DJI's list */
static void start(void)
{
    file(g_menu, "");
    file(g_enter, "");
    CHECK(UNTIL(has(g_status, "channel=R5")));
    CHECK(files_is_on(g_conf));
}
/* What the UI does when it starts; the statics are new in each child */
static void ui_starts(void) { econf_t c; old_mode_step(); g_coming = was_analog(&c); service_resume(); }
static void in_a_new_ui(void (*what)(void))
{
    fflush(stdout);
    const pid_t pid = fork();
    int st = 1;
    if (pid == 0) { g_fails = 0; ui_starts(); what(); fflush(stdout); _exit(g_fails != 0); }
    CHECK(pid > 0 && waitpid(pid, &st, 0) == pid);
    g_fails += st != 0;
}
static void off_and_on(void)                    /* run/ may be on flash: its files are still there */
{
    static int n;
    char id[32];
    if (service_runs()) kill_service();
    snprintf(id, sizeof id, "power-on-%d\n", ++n);
    file("boot", id);
    file(g_radio, "another power-on");
    (void)unlink("hooked");
}

static void starts_and_stops(void)
{
    g_watch = 1;
    start();
    stop();
    start();
    g_watch = 0;
    CHECK(g_steps > 20 && g_said_on == 0);
    CHECK(has(g_conf, "theme=Ember") && has(g_conf, "channel=4"));
}
static void comes_back_after_a_crash(void)      /* the service is killed */
{
    CHECK(service_runs());
    kill_service();
    CHECK(UNTIL(has(g_status, "channel=R5")) && files_is_on(g_conf) && !has(g_conf, "mode=1"));
    kill_service();                             /* and now the UI, too */
}
static void comes_back(void) { CHECK(g_coming && UNTIL(has(g_status, "channel=R5"))); }
static void stays_off(void)
{
    CHECK(!g_coming && !files_is_on(g_conf));
    ROUNDS(60);
    CHECK(!service_runs() && !there(g_cmd) && !files_is_on(g_conf) && !has(g_conf, "mode=1"));
}

/* An older Analog's file */
static void was_put_to_0(void)
{
    char b[512];
    struct stat st;
    CHECK(read_file(g_conf, b, sizeof b) > 0 && !strcmp(b, "# by hand\nmode=0\n" R5));     /* before the first use */
    CHECK(stat(g_conf, &st) == 0 && st.st_size == (off_t)strlen("# by hand\nmode=0\n" R5));
    stays_off();
}
static void not_while_it_runs(void)
{
    CHECK(service_runs() && files_is_on(g_conf) && has(g_conf, "mode=1"));                  /* and it is not called off */
    ROUNDS(90);
    CHECK(service_runs() && has(g_conf, "mode=1"));
    kill_service();                             /* it comes back, as from ours */
    CHECK(UNTIL(has(g_status, "channel=R5")));
    stop();
}
static void one_that_was_killed_comes_back(void) { CHECK(!has(g_conf, "mode=1")); comes_back(); stop(); }
static void of_a_damaged_one_only_the_digit(void)
{
    static const char is[] = "mode=0\nx=\0\0\nband=R\n\xff\xff\nmode=0\ntheme=Emb";
    char b[512], copy[300];
    CHECK(read_file(g_conf, b, sizeof b) == (long)sizeof is - 1 && !memcmp(b, is, sizeof is - 1));
    snprintf(copy, sizeof copy, "%s.broken", g_conf);
    CHECK(!there(copy));                        /* that comes when it is written anew (conf_take.h) */
    stays_off();
}
static void of_a_large_one_too(void) { struct stat st; CHECK(stat(g_conf, &st) == 0 && st.st_size == 7 + 9000 && !has(g_conf, "mode=1")); stays_off(); }
static void unreadable(void) { stays_off(); CHECK(access(g_conf, F_OK) == 0); }

int main(int argc, char **argv)
{
    char dir[] = "/tmp/tg-mode-XXXXXX", c[100];
    if (argc < 2 || !mkdtemp(dir) || chdir(dir) != 0) return 2;
    g_keep = argc > 2 ? argv[2] : NULL;
    if (mkdir("root", 0700) || mkdir("root/run", 0700) || mkdir("root/run/radio", 0700)) return 2;
    setenv("OBEY_DIR", dir, 1);
    H = &HOST;
    g_managed = 0;
    const struct { char *p; size_t n; const char *name; } names[] = {
        { g_cmd, sizeof g_cmd, "analog.cmd" }, { g_status, sizeof g_status, "analog.status" },
        { g_lock, sizeof g_lock, "service.lock" }, { g_radio, sizeof g_radio, "radio" }, { g_out, sizeof g_out, "service.log" },
        { g_enter, sizeof g_enter, "analog-enter" }, { g_menu, sizeof g_menu, "menu.cmd" }, { g_leave, sizeof g_leave, "analog-leave" },
        { g_flying, sizeof g_flying, FILES_FLYING }, { g_conf, sizeof g_conf, "analog.conf" },
    };
    for (size_t i = 0; i < sizeof names / sizeof *names; i++) snprintf(names[i].p, names[i].n, "%s/%s", dir, names[i].name);
    snprintf(g_view, sizeof g_view, "%s", argv[1]);
    file("boot", "power-on-0\n");
    file("air", "link=1\nvideo=1\nsignal_db=-60\n");

    file(g_conf, R5);
    in_a_new_ui(starts_and_stops);
    in_a_new_ui(comes_back_after_a_crash);
    in_a_new_ui(comes_back);
    off_and_on();
    in_a_new_ui(stays_off);

    file(g_conf, "# by hand\nmode=1\n" R5);
    in_a_new_ui(was_put_to_0);
    off_and_on();
    in_a_new_ui(starts_and_stops);
    file(g_conf, "mode=1\n" R5);
    unlink("analog.on");
    in_a_new_ui(not_while_it_runs);
    in_a_new_ui(starts_and_stops);
    kill_service();
    file(g_conf, "mode=1\n" R5);
    unlink("analog.on");
    in_a_new_ui(one_that_was_killed_comes_back);

    off_and_on();
    static const char bad[] = "mode=1\nx=\0\0\nband=R\n\xff\xff\nmode=1\ntheme=Emb";
    FILE *f = fopen(g_conf, "w");
    CHECK(f && fwrite(bad, 1, sizeof bad - 1, f) == sizeof bad - 1 && fclose(f) == 0);
    in_a_new_ui(of_a_damaged_one_only_the_digit);
    f = fopen(g_conf, "w");
    CHECK(f && fputs("mode=1\n", f) >= 0);
    for (int i = 0; f && i < 9000; i++) fputc('x', f);
    CHECK(f && fclose(f) == 0);
    in_a_new_ui(of_a_large_one_too);
    CHECK(unlink(g_conf) == 0 && mkdir(g_conf, 0700) == 0);
    in_a_new_ui(unreadable);

    snprintf(c, sizeof c, "rm -rf %s", dir);
    CHECK(chdir("/") == 0 && system(c) == 0);
    printf("mode_now: %d failed\n", g_fails);
    return g_fails != 0;
}
