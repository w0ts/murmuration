/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* hook/cp_mrc4.h with antennas 0 and 1 on another channel: whatever they hear stays out of the picture */
#define TG_SCAN_BESIDE 1
#include "../view/side.h"
#include "../hook/cp_mrc4.h"
#include "../hook/cp_offload.h"
#include "../view/fastgain.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
static int fails;
#define CHECK(c) do { if (!(c)) { fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); } } while (0)
enum { N = 2048 };
static uint32_t buf[2 * N];
static double phase;
static int8_t c8(double v) { return (int8_t)(v > 127 ? 127 : v < -128 ? -128 : lrint(v)); }
/* the picture's tone on all antennas, or on 2 and 3 with a stranger on 0 and 1 */
static void piece(double stranger, double ours)
{
    static double sp;
    static const double off[4] = { 0.3, 1.4, -2.0, 2.6 };
    for (int k = 0; k < N; k++) {
        int8_t i[4], q[4];
        for (int a = 0; a < 4; a++) {
            const double p = stranger > 0 && a < 2 ? sp : phase + off[a], x = stranger > 0 && a < 2 ? stranger : ours;
            i[a] = c8(x * cos(p) + rand() % 9 - 4); q[a] = c8(x * sin(p) + rand() % 9 - 4);
        }
        for (int w = 0; w < 2; w++) buf[2 * k + w] = (uint32_t)(uint8_t)i[2 * w] | (uint32_t)(uint8_t)q[2 * w] << 8 | (uint32_t)(uint8_t)i[2 * w + 1] << 16 | (uint32_t)(uint8_t)q[2 * w + 1] << 24;
        phase += 0.07; sp -= 0.31;
    }
}
/* how far the output is from the picture's tone, in radians (rms), a constant turn taken away */
static double wrong(const uint8_t *o, double from)
{
    double c = 0, s = 0, e = 0;
    for (int k = 0; k < N; k++) { const double d = atan2((int8_t)o[2 * k + 1], (int8_t)o[2 * k]) - (from + 0.07 * k); c += cos(d); s += sin(d); }
    const double turn = atan2(s, c);
    for (int k = 0; k < N; k++) { double d = atan2((int8_t)o[2 * k + 1], (int8_t)o[2 * k]) - (from + 0.07 * k) - turn; d = atan2(sin(d), cos(d)); e += d * d; }
    return sqrt(e / N);
}
int main(void)
{
    static uint8_t o[2 * N];
    static cp_mrc4_t m;
    uint32_t full = 0, looked = 0;
    cp_mrc4_reset(&m);
#define RUN(how_) do { m.how = (how_); peak = cp_mrc4_run(&m, buf, N, 2u, 0u, 0u, FG_TOP >> 4, o, &full, &looked); } while (0)
    uint32_t peak;
    for (int i = 0; i < 20; i++) { const double p = phase; piece(0, 40); RUN(CP_W_SMOOTH); if (i > 2) CHECK(wrong(o, p) < 0.1); }
    CHECK((m.W[0] || m.W[1]) && (m.W[2] || m.W[3]));
    /* away: a loud stranger, also right from the first piece, and in a burst */
    for (int i = 0; i < 200; i++) {
        const double p = phase;
        m.out = 1;
        piece(i & 1 ? 120 : 3, i > 100 && i < 110 ? 110 : 40);
        RUN(CP_W_SMOOTH);
        const double w = wrong(o, p);
        if (w > 0.15 || m.W[0] || m.W[1] || m.W[2] || m.W[3] || m.ref < 2) { CHECK(!"the stranger is heard"); printf("  piece %d: %.2f, weights %d %d %d %d, ref %d\n", i, w, m.W[0], m.W[1], m.W[2], m.W[3], (int)m.ref); break; }
        if (i & 1 && i < 100) CHECK(peak < 1200);       /* it does not lower the picture's gain either */
    }
    /* back: they help again, and are in phase */
    for (int i = 0; i < 40; i++) { const double p = phase; m.out = 0; piece(0, 40); RUN(CP_W_SMOOTH); if (wrong(o, p) > 0.15) { CHECK(!"coming back spoils the picture"); break; } }
    CHECK((m.W[0] || m.W[1]) && (m.W[2] || m.W[3]));
    printf("%s\n", fails ? "failed" : "ok");
    return fails != 0;
}
