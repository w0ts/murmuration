"use strict";
// The button sounds: the goggles' own notes (web/c/sound.c), as a buzzer plays them. Silent until the first click, tap or key: a browser wants
// it so, and so do we. SPDX-License-Identifier: AGPL-3.0-or-later

function makeSound(M) {
  // DJI's player is silent for so long between two notes (preload/sound_patterns.h)
  const GAP = 0.006, LOUD = 0.35, EDGE = 0.001, HARMONICS = 24, RESTS_MS = 3000;
  const waves = new Map(), measured = { asked: 0, notes: [] };
  let air = null, last = null, rest = 0;

  /** On for `duty` percent of the time. Shorter is softer, as with the buzzer: nothing evens that out */
  function wave(duty) {
    if (!waves.has(duty)) {
      const real = new Float32Array(HARMONICS + 1);
      for (let n = 1; n <= HARMONICS; n++) real[n] = 2 / (n * Math.PI) * Math.sin(n * Math.PI * duty / 100);
      waves.set(duty, air.createPeriodicWave(real, new Float32Array(HARMONICS + 1), { disableNormalization: true }));
    }
    return waves.get(duty);
  }

  /** `at`: the notes in Home's memory (web/c/sound.c), 0: none. A new sound ends the one before */
  function play(at) {
    if (!at) return;
    measured.asked++;
    if (!air || document.hidden) return;
    const [count, ...all] = new Int32Array(M.HEAPU8.buffer, at, 1 + 3 * new Int32Array(M.HEAPU8.buffer, at, 1)[0]);
    clearTimeout(rest);
    if (air.state !== "running") air.resume().catch((e) => console.info(`sound: ${e.message}`));
    last?.disconnect();
    last = air.createGain();
    last.connect(air.destination);
    let when = air.currentTime + 0.005;
    measured.notes = [];
    for (let i = 0; i < count; i++) {
      const [hz, duty, ms] = all.slice(3 * i, 3 * i + 3), until = when + ms / 1000;
      if (hz > 0 && duty > 0) {
        const tone = air.createOscillator(), edge = air.createGain();
        tone.setPeriodicWave(wave(duty));
        tone.frequency.value = hz;
        edge.gain.setValueAtTime(0, when);
        edge.gain.linearRampToValueAtTime(LOUD, when + EDGE);
        edge.gain.setValueAtTime(LOUD, Math.max(when + EDGE, until - EDGE));
        edge.gain.linearRampToValueAtTime(0, Math.max(when + 2 * EDGE, until));
        tone.connect(edge).connect(last);
        tone.start(when);
        tone.stop(until + EDGE);
        measured.notes.push([hz, duty, ms]);
      }
      when = until + GAP;
    }
    // nothing to hear: the computer's sound may sleep
    rest = setTimeout(() => air.suspend(), RESTS_MS);
  }

  /** Somebody has clicked, tapped or pressed a key */
  function wake() {
    if (air) return;
    air = new AudioContext({ latencyHint: "interactive" });
    rest = setTimeout(() => air.suspend(), RESTS_MS);
  }
  return { play, wake, measured, get on() { return air !== null; } };
}
