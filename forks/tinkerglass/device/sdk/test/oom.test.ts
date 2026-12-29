// Who ends first when memory runs out (device/sdk/tg_oom.h): a program raises its own score, and only when it is switched on.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { linuxC } from "../../../host/testing.ts";
import { tmpDir } from "../../../host/leftovers.ts";

const { after, before, test } = linuxC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("tg-oom-");
const BIN = join(TMP, "oom_driver");
const CONFIG = join(TMP, "data/tinkerglass/config");
const SWITCH = join(CONFIG, "memory_order");

before(() => {
  mkdirSync(CONFIG, { recursive: true });
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-DTG_HOST", "-I", resolve(HERE, ".."), "-o", BIN, resolve(HERE, "oom_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const scores = (...raise: number[]) => {
  const r = spawnSync(BIN, raise.map(String), { env: { ...process.env, TG_ROOT: TMP }, encoding: "utf8", timeout: 15000 });
  assert.equal(r.status, 0, r.stderr);
  return { now: r.stdout.trim().split("\n").map(Number), said: r.stderr };
};

test("off: nothing changes and nothing is said", () => {
  rmSync(SWITCH, { force: true });
  const ours = Number(readFileSync("/proc/self/oom_score_adj", "utf8"));
  assert.deepEqual(scores(300, 1000), { now: [ours, ours], said: "" });
});

test("on: a score only goes up", () => {
  writeFileSync(SWITCH, "");
  assert.deepEqual(scores(300, 900, 600, 1000), { now: [300, 900, 900, 1000], said: "" });
});

test("one that cannot goes on, with one line", () => {
  writeFileSync(SWITCH, "");
  const { now, said } = scores(300, 2000);
  assert.deepEqual(now, [300, 300]);
  assert.equal(said, "out of memory, order: score 2000 not set: Invalid argument\n");
});
