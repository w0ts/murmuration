/*
 * ar8030_fastmath.h — sine, cosine and atan2 in single precision for the receiver's loops over tones: no branches, tables
 * or calls, so that a loop around them vectorizes.
 *
 * Copyright 2026 w0ts
 *
 * Angles are in radians; the sine is the first result, the cosine the second. Written from the textbook identities named
 * at each function. The polynomials are least-largest-error fits (Remez' exchange algorithm, 50 digits, coefficients then
 * rounded to float). "Error" is the largest absolute error against double precision, as measured, rounding included.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_AR8030_FASTMATH_H
#define FPVOS_AR8030_FASTMATH_H

#include <math.h>

/* First in a block: its sums may be added up in any order, which is what lets a sum over tones vectorize. */
#if defined(__clang__)
#define AR8030_FP_REASSOC _Pragma("clang fp reassociate(on)")
#else
#define AR8030_FP_REASSOC
#endif

/* Any angle the receiver has. sin and cos repeat every 2 pi, so the nearest whole number of turns comes off first; 2 pi is
 * taken off in two parts, the first with few enough bits that its product is exact (Cody and Waite), up to 4096 turns.
 * On what is left, [-pi, pi]: sin r = r P(r^2), fit 9.5e-8, and cos r = 1 + r^2 Q(r^2), fit 1.2e-8.
 * Error: 6e-7 up to 100 rad. Not finite in: NaN out. */
static inline void ar8030_fast_sincos(float a, float *s, float *c) {
    const float turns = nearbyintf(a * 0.159154943f);
    const float r = (a - turns * 6.28125f) - turns * 1.93530718e-3f;
    const float z = r * r;
    const float p = 0.999999583f + z * (-0.166665539f + z * (8.33240803e-3f + z * (-1.98087408e-4f + z * (2.69982297e-6f + z * -2.03662331e-8f))));
    const float q = -0.499999911f + z * (0.0416665189f + z * (-1.38879055e-3f + z * (2.47716434e-5f + z * (-2.70934862e-7f + z * 1.72906212e-9f))));
    *s = r * p;
    *c = 1.0f + z * q;
}

/* Small angles, the same two forms without the turns. Fitted on [-pi/4, pi/4]: sin 5.6e-7, cos 3.2e-8.
 * Error: 7e-7 there; 5e-5 at 1 rad, and growing from there. */
static inline void ar8030_small_sincos(float a, float *s, float *c) {
    const float z = a * a;
    *s = a * (0.999994993f + z * (-0.166601613f + z * 8.12155753e-3f));
    *c = 1.0f + z * (-0.499998957f + z * (0.0416562930f + z * -1.3597823e-3f));
}

/* The angle of (x, y), -pi to pi. With t the smaller of |x| and |y| over the larger, atan t = t P(t^2) on [0, 1], fit 2.5e-7;
 * atan(1/t) = pi/2 - atan t brings back |y| > |x|, pi - angle brings back x < 0, and the angle has the sign of y.
 * Error: 6e-7. (0, 0) gives 0. One infinite: the right angle (0, pi or +-pi/2). Both infinite, or either NaN: NaN out, by
 * the last line for the latter (their sum is NaN only then). Never infinite: a caller unwraps the angle in a loop. */
static inline float ar8030_fast_atan2(float y, float x) {
    const float ax = fabsf(x), ay = fabsf(y);
    const float large = ax > ay ? ax : ay, small = ax > ay ? ay : ax;
    const float t = small / (large > 0.0f ? large : 1.0f);
    const float z = t * t;
    const float near = t * (0.999996126f + z * (-0.333173692f + z * (0.198078156f + z * (-0.132333428f + z * (0.0796236992f + z * (-0.0336042419f + z * 6.81179995e-3f))))));
    const float right = ay > ax ? 1.57079633f - near : near;
    const float angle = copysignf(x < 0.0f ? 3.14159265f - right : right, y), sum = ax + ay;
    return sum != sum ? sum : angle;
}

#endif
