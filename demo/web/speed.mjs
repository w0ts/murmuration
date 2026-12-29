// How fast one processor of this computer is, as a part of the one that the limits of the frame rate in try.mjs were set on: 1 is as fast, or
// faster, 0.5 half. A runner on GitHub is slower and has no graphics chip: SPEED=$(node speed.mjs) tells try.mjs so. The work is the like of what
// the demo does, mixing colours and counting with fractions, but nothing of the demo: a demo that gets slower is still found.
// What the browser itself needs to show a picture is not in it: the check on the Mac, where SPEED is 1, stays the one for smoothness.
// SPDX-License-Identifier: AGPL-3.0-or-later
const REFERENCE_MS = 18.8;   // an Apple M4 Max, the best of 15 rounds
const LEAST = 0.25;       // slower than that says nothing about the demo any more

const picture = new Uint32Array(1920 * 1080).map((_, i) => Math.imul(i, 2654435761));
function round() {
  const from = performance.now();
  let sum = 0;
  for (let pass = 0; pass < 8; pass++) {
    for (let i = 0; i < picture.length; i++) {
      const one = picture[i], part = (i + pass) & 255;
      const red = ((one >>> 16 & 255) * part + 90 * (255 - part)) >> 8, green = ((one >>> 8 & 255) * part + 40 * (255 - part)) >> 8, blue = ((one & 255) * part + 160 * (255 - part)) >> 8;
      picture[i] = red << 16 | green << 8 | blue;
    }
    for (let i = 0; i < 400_000; i++) sum += Math.sqrt(i + pass) * 0.5 + 1 / (i + 1);
  }
  if (!Number.isFinite(sum)) throw new Error("speed.mjs: the sum is no number");
  return performance.now() - from;
}
const best = Math.min(...Array.from({ length: 15 }, round)), speed = Math.min(1, REFERENCE_MS / best);
process.stderr.write(`speed: ${best.toFixed(1)} ms, here ${speed.toFixed(2)} of the computer that the limits are from\n`);
if (speed < LEAST) { process.stderr.write(`speed: less than ${LEAST}: too slow to test the frame rate\n`); process.exit(1); }
process.stdout.write(speed.toFixed(2));
