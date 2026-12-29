// alone.h: a receiver is asked for and no home screen lives: core.display starts it again, hidden.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("alone-");
const BIN = join(TMP, "alone");
before(() => { execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-I", resolve(HERE, ".."), "-o", BIN, resolve(HERE, "alone_driver.c")]); });
after(() => rmSync(TMP, { recursive: true, force: true }));

const look = (steps: string) => execFileSync(BIN, steps.split(" ")).toString().trim();

test("after 1 s without a home screen, not in a gap", () => {
  assert.equal(look("a100"), "1000 .");
  assert.equal(look("a4 h1 a4 h1 a4"), ".");
});

test("each start makes the next wait ten times as long", () => {
  assert.equal(look("a100 o a100 o a600 o a100"), "1000 10000 100000 .");
});

test("a start put off waits again", () => {
  assert.equal(look("a100 n a4"), "1000 .");
  assert.equal(look("a100 n a100"), "1000 1000 .");
});

test("when the goggles themselves stand still, that counts for 0.4 s at most", () => {
  assert.equal(look("a2 j"), ".");
  assert.equal(look("a2 j a1"), "1000 .");
});
