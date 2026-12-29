/* The home screen in a window on the Mac. The app is the goggles' own code in its own process: it writes its frames to a
 * pipe and reads its buttons from stdin (tg_ui's host build). It is built and started anew when a source is saved, and a
 * crash is reported, not hidden.   window <out dir> <source dir> <build command> [--selftest <picture.bmp>] */
#include <SDL.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

enum { HELD_MS = 1500 /* as tg_ui on the goggles */, W = 1920, H = 1080, HEAD = 17 /* "P6\n1920 1080\n255\n" */, FRAME = HEAD + W * H * 3 };

typedef struct { pid_t pid; int keys, frames; size_t got; unsigned shown; int failed; } app_t;
static unsigned char g_frame[FRAME];
static const char *g_out, *g_src, *g_build;
static SDL_Window *g_win;

static void title(const char *s) { SDL_SetWindowTitle(g_win, s); printf("sim: %s\n", s); fflush(stdout); }

static double newest(void) {
    double t = 0;
    DIR *d = opendir(g_src);
    if (!d) return 0;
    for (struct dirent *e; (e = readdir(d));) {
        char p[1024];
        struct stat st;
        const char *dot = strrchr(e->d_name, '.');
        if (!dot || (strcmp(dot, ".c") && strcmp(dot, ".h"))) continue;
        snprintf(p, sizeof p, "%s/%s", g_src, e->d_name);
        if (stat(p, &st)) continue;
        const double m = (double)st.st_mtimespec.tv_sec + st.st_mtimespec.tv_nsec / 1e9;
        if (m > t) t = m;
    }
    closedir(d);
    return t;
}

static void app_stop(app_t *a) {
    if (a->pid > 0) { kill(a->pid, SIGKILL); waitpid(a->pid, NULL, 0); }
    if (a->keys >= 0) close(a->keys);
    if (a->frames >= 0) close(a->frames);
    *a = (app_t){ .keys = -1, .frames = -1 };
}

static int app_start(app_t *a) {
    char fifo[1024], bin[1024];
    int in[2];
    snprintf(fifo, sizeof fifo, "%s/frames", g_out);
    snprintf(bin, sizeof bin, "%s/home", g_out);
    unlink(fifo);
    if (mkfifo(fifo, 0600) || pipe(in)) { perror("sim"); return -1; }
    *a = (app_t){ .keys = in[1], .frames = open(fifo, O_RDWR | O_NONBLOCK | O_CLOEXEC) };
    if (a->frames < 0) { perror(fifo); close(in[0]); return -1; }
    fcntl(in[1], F_SETFD, FD_CLOEXEC);
    a->pid = fork();
    if (a->pid == 0) {
        dup2(in[0], 0);
        close(in[0]);
        setenv("TG_UI_KEYS", "-", 1);
        setenv("TG_UI_DUMP", fifo, 1);
        execl(bin, "home", (char *)NULL);
        perror(bin);
        _exit(127);
    }
    close(in[0]);
    if (a->pid < 0) { perror("fork"); return -1; }
    title("Home: arrows, Enter = OK, Esc = Back (hold it: Back held), R = start again");
    return 0;
}

static int build_and_start(app_t *a) {
    title("building...");
    if (system(g_build) != 0) { title("BUILD FAILED: see the terminal (the old one still runs)"); return -1; }
    app_stop(a);
    return app_start(a);
}

/* 1: a whole new frame */
static int app_frame(app_t *a) {
    while (a->frames >= 0) {
        const ssize_t n = read(a->frames, g_frame + a->got, FRAME - a->got);
        if (n <= 0) {      /* the pipe is small: a frame that has begun is waited for */
            struct pollfd pf = { a->frames, POLLIN, 0 };
            if (a->got && poll(&pf, 1, 20) > 0) continue;
            return 0;
        }
        a->got += (size_t)n;
        if (a->got == FRAME) { a->got = 0; a->shown++; return 1; }
    }
    return 0;
}

static void app_check(app_t *a) {
    int st;
    char s[128];
    if (a->pid <= 0 || waitpid(a->pid, &st, WNOHANG) != a->pid) return;
    a->pid = 0;
    a->failed = st != 0;
    if (WIFSIGNALED(st)) snprintf(s, sizeof s, "CRASHED (signal %d): see the terminal", WTERMSIG(st));
    else if (WEXITSTATUS(st)) snprintf(s, sizeof s, "CRASHED (exit %d): see the terminal", WEXITSTATUS(st));
    else snprintf(s, sizeof s, "the app has closed; R = start again");
    title(s);
}

static const char *key_name(SDL_Keycode k) {
    switch (k) {
    case SDLK_UP: return "UP\n";
    case SDLK_DOWN: return "DOWN\n";
    case SDLK_LEFT: return "LEFT\n";
    case SDLK_RIGHT: return "RIGHT\n";
    case SDLK_RETURN: return "OK\n";
    default: return NULL;
    }
}

static void send(const app_t *a, const char *k) {
    if (k && a->pid > 0 && write(a->keys, k, strlen(k)) < 0) perror("sim: key");
}

static void push(Uint32 type, SDL_Keycode k) {
    SDL_Event e = { .key = { .type = type, .keysym.sym = k } };
    SDL_PushEvent(&e);
}

int main(int argc, char **argv) {
    if (argc < 4) { fprintf(stderr, "use sim/run.sh\n"); return 2; }
    g_out = argv[1]; g_src = argv[2]; g_build = argv[3];
    const char *shot = argc > 5 && !strcmp(argv[4], "--selftest") ? argv[5] : NULL;
    signal(SIGPIPE, SIG_IGN);
    if (SDL_Init(SDL_INIT_VIDEO)) { fprintf(stderr, "SDL: %s\n", SDL_GetError()); return 1; }
    g_win = SDL_CreateWindow("Home", SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED, W / 2, H / 2, SDL_WINDOW_RESIZABLE | SDL_WINDOW_ALLOW_HIGHDPI);
    SDL_Renderer *r = g_win ? SDL_CreateRenderer(g_win, -1, 0) : NULL;
    SDL_Texture *t = r ? SDL_CreateTexture(r, SDL_PIXELFORMAT_RGB24, SDL_TEXTUREACCESS_STREAMING, W, H) : NULL;
    if (!t) { fprintf(stderr, "SDL: %s\n", SDL_GetError()); return 1; }
    SDL_RenderSetLogicalSize(r, W, H);

    app_t a = { .keys = -1, .frames = -1 };
    double built = newest();
    int run = 1, rc = 0;
    if (build_and_start(&a) && shot) return 1;
    const Uint32 began = SDL_GetTicks();
    Uint32 looked = began, held = 0;       /* held: since when Esc is down, 0: it is not, or has been told */
    while (run) {
        SDL_Event e;
        while (SDL_PollEvent(&e)) {
            if (e.type == SDL_QUIT) run = 0;
            const int esc = (e.type == SDL_KEYDOWN || e.type == SDL_KEYUP) && e.key.keysym.sym == SDLK_ESCAPE;
            if (esc && e.type == SDL_KEYDOWN && !e.key.repeat) held = SDL_GetTicks() | 1;
            if (esc && e.type == SDL_KEYUP && held) { held = 0; send(&a, "BACK\n"); }
            if (esc || e.type != SDL_KEYDOWN) continue;
            if (e.key.keysym.sym == SDLK_r) { app_stop(&a); app_start(&a); }
            else send(&a, key_name(e.key.keysym.sym));
        }
        if (held && SDL_GetTicks() - held >= HELD_MS) { held = 0; send(&a, "EXIT\n"); }
        if (app_frame(&a)) {
            SDL_UpdateTexture(t, NULL, g_frame + HEAD, W * 3);
            /* tg_ui draws one frame of its own first; the third is the answer to the button */
            if (shot && a.shown == 2) {
                push(SDL_KEYDOWN, SDLK_RIGHT);
            } else if (shot && a.shown == 3) {
                FILE *f = fopen(shot, "wb");
                rc = !f || fwrite(g_frame, 1, FRAME, f) != FRAME;
                if (f) fclose(f);
                push(SDL_KEYDOWN, SDLK_ESCAPE);         /* a short one: back to the first aircraft */
                push(SDL_KEYUP, SDLK_ESCAPE);
            } else if (shot && a.shown == 4) push(SDL_KEYDOWN, SDLK_ESCAPE);     /* held: the app closes */
        }
        app_check(&a);
        if (shot && run && a.pid == 0) { rc |= a.shown < 4 || a.failed; run = 0; }
        if (shot && SDL_GetTicks() - began > 8000) { fprintf(stderr, "sim: selftest ran out of time\n"); rc = 1; run = 0; }
        if (SDL_GetTicks() - looked > 300) {
            looked = SDL_GetTicks();
            const double now = newest();
            if (now > built) { built = now; build_and_start(&a); }
        }
        SDL_RenderClear(r);
        SDL_RenderCopy(r, t, NULL, NULL);
        SDL_RenderPresent(r);
        SDL_Delay(8);
    }
    app_stop(&a);
    SDL_Quit();
    return rc;
}
