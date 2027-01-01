// The player of the goggles' video keeps near the newest picture: node --test os/plugins/airdrop/film.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const code = readFileSync(new URL("src/film.js", import.meta.url), "utf8");
/** One picture of a video, whole in itself. */
const KEY = Buffer.from("AAAAAQkQAAAAAWdkEAusuFG/JgIgAAADACAAAAeAgAAAAAFo7g8siwAAAWWIhAS//ujJ/MsrRN3T6cOWUK9pxzCPR0w6vUco+Q2riUyd9khRleSt1VbJAZcABgwWpXE=", "base64");

/** A browser that takes in all at once. `clock.now`: its time, in ms. */
function player() {
  const clock = { now: 5000 }, got = [];
  class Buffer extends EventTarget {
    updating = false;
    buffered = { length: 1, start: () => 0, end: () => 0 };
    appendBuffer(all) { got.push(all); this.dispatchEvent(new Event("updateend")); }
  }
  class MediaSource extends EventTarget {
    static isTypeSupported() { return true; }
    readyState = "open";
    addSourceBuffer() { return new Buffer(); }
  }
  const video = { currentTime: 0, playbackRate: 1, paused: false, error: null };
  const url = { createObjectURL: () => "blob:", revokeObjectURL() {} };
  const Film = new Function("self", "MediaSource", "URL", "performance", `${code}\nreturn Film;`)({ MediaSource }, MediaSource, url, { now: () => clock.now });
  return { clock, got, video, film: new Film(video, [64, 64]) };
}

/** When each picture begins, as the player was told. */
function begins(got) {
  const all = Buffer.concat(got.map((part) => Buffer.from(part))), times = [];
  for (let at = all.indexOf("tfdt"); at >= 0; at = all.indexOf("tfdt", at + 1)) times.push(Number(all.readBigUInt64BE(at + 8)));
  return times;
}

test("a picture does not wait for the next one", () => {
  const { film, got } = player();
  film.add(1000, true, KEY);
  assert.deepEqual(begins(got), [0]);
  film.add(1021, true, KEY);
  film.add(1042, true, KEY);
  assert.deepEqual(begins(got), [0, 21, 42]);
});

test("a pause is left out, also when the goggles' clock begins anew", () => {
  const { film, got } = player();
  for (const ms of [2 ** 32 - 10, 11, 60_000, 60_021]) film.add(ms, true, KEY);
  assert.deepEqual(begins(got), [0, 21, 121, 142]);
});

test("it stays near the newest picture, and further from it while the line is uneven", () => {
  const { film, video, clock } = player();
  /** `late`: of each picture, in ms. How fast it plays 30 ms behind the newest one. */
  const plays = (late, many) => {
    for (let i = 0; i < many; i++) {
      ms += 21;
      clock.now = 5000 + ms + late(i);
      film.add(ms, true, KEY);
    }
    video.currentTime = film.at / 1000 - 0.03;
    film.follow();
    return video.playbackRate;
  };
  let ms = 0;
  assert.ok(plays(() => 0, 50) > 1.05, "it hurries");
  assert.ok(plays((i) => i % 3 * 30, 50) < 0.95, "it holds back");
  assert.ok(plays(() => 0, 200) > 1.05, "the line is even again");
  video.currentTime = film.at / 1000 - 2;
  film.follow();
  assert.equal(video.currentTime, film.at / 1000, "far behind: it jumps");
  video.currentTime = film.at / 1000 + 2;
  film.follow();
  assert.equal(video.currentTime, film.at / 1000, "ahead of it: it jumps back");
});

test("its speed is left alone while it is nearly right", () => {
  const { film, video, clock } = player(), speeds = [];
  let speed = 1;
  Object.defineProperty(video, "playbackRate", { get: () => speed, set: (now) => { speed = now; speeds.push(now); } });
  for (let i = 1; i < 200; i++) {
    clock.now = 5000 + i * 21;
    video.currentTime = (film.at + (i > 1 ? 21 : 0) - 10 - i % 5) / 1000;
    film.add(1000 + i * 21, true, KEY);
  }
  assert.deepEqual(speeds, []);
  video.currentTime = film.at / 1000 - 0.08;
  film.follow();
  assert.deepEqual(speeds.map((s) => s.toFixed(2)), ["1.25"]);
});
