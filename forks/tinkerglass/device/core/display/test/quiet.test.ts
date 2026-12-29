// quiet.h: after the home screen has gone from over an armed aircraft, Back opens nothing for a second.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("quiet-");
const BIN = join(TMP, "quiet");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-o", BIN, resolve(HERE, "quiet_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const drive = (steps: string) => execFileSync(BIN, { input: steps + "\n" }).toString().trim();

test("in flight: dropped for a second, then it opens", () => {
  assert.equal(drive("a1 h1 +2000 h0 b +100 b +400 b +499 b +1 b"), "----o");
});

test("a dropped press does not make it longer", () => {
  assert.equal(drive("a1 h1 +2000 h0 " + "+90 b ".repeat(11) + "+10 b"), "-----------o");
});

test("not on the ground, and not when it has landed since", () => {
  assert.equal(drive("a0 h1 +2000 h0 b +100 b"), "oo");
  assert.equal(drive("a1 h1 +2000 h0 +100 b a0 b"), "-o");
  assert.equal(drive("a0 h1 +2000 h0 +100 a1 b"), "o", "closed on the ground, armed after it");
});

test("the home screen was never there, or is there", () => {
  assert.equal(drive("a1 +5000 b"), "o");
  assert.equal(drive("a1 h1 +2000 h0 +1200 b h1 +3000 h0 +200 b +900 b"), "o-o");
});
