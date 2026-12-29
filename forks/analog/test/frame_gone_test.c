// SPDX-License-Identifier: AGPL-3.0-or-later
/* The radio uses a frame's place in its ring again as soon as radio_done() is called, while the decoder still works on what
 * came in it. Here the viewer's own frame_in() gets every format, the frame's memory is gone right after it, and a decoder in
 * its own thread looks at each block late: -fsanitize=address tells who still reads the frame, and the decoder must get the
 * same as with the frames left alone. -DKEPT=1 is a viewer whose blocks point into the frame: the test must then fail.
 * Only frame_in() and what it calls run; the linker leaves out the rest of the viewer:
 *   cc -std=gnu11 -D_GNU_SOURCE -g -O1 -fsanitize=address -DCVBS_OUT_YUV -ffunction-sections -fdata-sections -Wl,--gc-sections -I. -Iview -Igen \
 *      -I$T/sdk -I$T/runtime/common -o t test/frame_gone_test.c view/{offset,pair,mrc4,iqlp,follow}.c -lm -lpthread
 *   (T: tinkerglass/device; on the Mac -Wl,-dead_strip, and a sys/eventfd.h that declares eventfd()) */
#include <sys/wait.h>
#define main view_main
#include "../view/view.c"
#undef main

#define FRAMES 600
static const uint32_t k_fmt[] = { IQP_FMT_PHASE8, IQP_FMT_IQ44, IQP_FMT_PH8X2, IQP_FMT_IQ8X4, IQP_FMT_IQ8_MRC4 };
void radio_gain(int db) { (void)db; }
void radio_gain_again(int db) { (void)db; }
uint64_t now_us(void) { static uint64_t t; return __atomic_add_fetch(&t, 130, __ATOMIC_RELAXED); }

static uint64_t g_sum;
static unsigned g_blocks;
static const uint8_t *g_body[BLOCKS];   /* -DKEPT */
/* As the decoder: a block at a time, in its pieces, and behind */
static void *late(void *arg) {
    (void)arg;
    for (unsigned i = 0; i < FRAMES; i++) {
        pthread_mutex_lock(&C.mu);
        while (C.wr == C.rd) pthread_cond_wait(&C.cv, &C.mu);
        block_t *b = &C.b[C.rd % BLOCKS];
        pthread_mutex_unlock(&C.mu);
        if (i % 8 == 0) usleep(2000);
        for (int from = 0, to; from < b->n; from = to) {
            to = piece_end(from, b->n);
            block_wait(b, (unsigned)to);
            const uint8_t *ph = b->ph;
#if KEPT
            ph = __atomic_load_n(&g_body[C.rd % BLOCKS], __ATOMIC_ACQUIRE);
            if (!ph) ph = b->ph;
#endif
            for (int k = from; k < to; k++) g_sum = (g_sum ^ ph[k]) * 1099511628211ull;
        }
        pthread_mutex_lock(&C.mu);
        g_blocks++;
        C.rd++;
        pthread_cond_broadcast(&C.cv);
        pthread_mutex_unlock(&C.mu);
    }
    return NULL;
}

static uint64_t run(int alone) {
    static radio_frame_t *left[FRAMES];
    uint32_t r = 99;
    pthread_t t;
    memset(&C.b, 0, sizeof C.b);
    C.wr = C.rd = 0; g_blocks = 0;
    g_sum = 14695981039346656037ull;
    offset_regain();
    if (pthread_create(&t, NULL, late, NULL) != 0) abort();
    for (unsigned i = 0; i < FRAMES; i++) {
        const uint32_t fmt = k_fmt[i / 7 % 5];
        radio_frame_t *f = malloc(sizeof *f);
        if (!f) abort();
        memset(f, 0, sizeof *f);
        for (size_t k = sizeof f->u.h; k < sizeof f->u.bytes; k++) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; f->u.bytes[k] = (uint8_t)r; }
        const int room = (int)(sizeof f->u.bytes - sizeof f->u.h) - 64;
        int n = fmt == IQP_FMT_IQ8X4 ? room / 8 : fmt == IQP_FMT_PH8X2 || fmt == IQP_FMT_IQ8_MRC4 ? room / 2 : room;
        if (n > 8176) n = 8176;
        f->u.h.n = (uint16_t)n; f->u.h.fmt = (uint8_t)(fmt | (i / 50 % 4) << 4); f->u.h.peak = 900;
        f->pos = i * 8176u; f->run = 1; f->gain_epoch = i / 200;
        f->body = f->u.bytes + sizeof f->u.h;
        __atomic_store_n(&g_body[i % BLOCKS], fmt == IQP_FMT_PHASE8 ? f->body : NULL, __ATOMIC_RELEASE);
        frame_in(f);
        if (alone) left[i] = f;
        else { memset(f, 0xa5, sizeof *f); free(f); }
    }
    pthread_join(t, NULL);
    if (alone) for (unsigned i = 0; i < FRAMES; i++) free(left[i]);
    return g_sum;
}

/* In a process of its own: what the cleaner learns from block to block starts afresh */
static uint64_t apart(int alone) {
    int p[2];
    uint64_t said[2] = { 0 };
    if (pipe(p) != 0) abort();
    const pid_t child = fork();
    if (child < 0) abort();
    if (!child) {
        said[0] = run(alone);
        said[1] = g_blocks;
        _exit(write(p[1], said, sizeof said) == (ssize_t)sizeof said ? 0 : 1);
    }
    close(p[1]);
    int how = 1;
    const int got = read(p[0], said, sizeof said) == (ssize_t)sizeof said;
    close(p[0]);
    if (waitpid(child, &how, 0) != child || how || !got || said[1] != FRAMES) { printf("frame_gone_test: a run ended early\n"); exit(1); }
    return said[0];
}

int main(void) {
    int bad = 0;
    g_file = stdin;                     /* no radio: its gain is not followed */
    for (int way = 0; way < 3; way++) { /* plain, with the channel filter, and with weak_recovery */
        g_lowpass = way == 1; g_follow = way == 2; g_flags = IQP_F_BW(5);
        const uint64_t a = apart(1), again = apart(1), b = apart(0);
        printf("frame_gone_test: %016llx left alone, %016llx again, %016llx gone\n", (unsigned long long)a, (unsigned long long)again, (unsigned long long)b);
        fflush(stdout);
        bad += a != b || a != again;
    }
    if (bad) printf("frame_gone_test: %d not the same\n", bad);
    return bad != 0;
}
