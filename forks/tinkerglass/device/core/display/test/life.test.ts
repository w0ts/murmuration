// tg_life.h: core.display takes a hung app's popup off the screen, and leaves a slow one alone.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("life-");
const BIN = join(TMP, "life");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-I", resolve(HERE, "../../../sdk"), "-o", BIN, resolve(HERE, "life_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const look = (steps: string) => execFileSync(BIN, steps.split(" ")).toString().trim();

test("halted, or waiting for something that never comes: hung after 1.5 s", () => {
  assert.equal(look("r500"), "1500");
  assert.equal(look("sT r500"), "1500");
});

test("in a circle: hung as soon as it has had the processor long enough", () => {
  assert.equal(look("sR c20 r500"), "1500");
  assert.equal(look("sR c4 r500"), "4500", "on busy goggles later");
});

test("slow is not hung: it waits for the storage, or gets no processor", () => {
  assert.equal(look("sD r249"), "alive");
  assert.equal(look("sR c1 r249"), "alive");
  assert.equal(look("sD r500"), "5000", "but not for ever");
  assert.equal(look("n r500"), "5000", "nothing known about it");
});

test("a count starts it again, however many", () => {
  assert.equal(look("r74 b r74 b r74 b r74"), "alive");
  assert.equal(look("sD r240 b sS r500"), "1500");
});

test("when the goggles themselves stand still, no time passes", () => {
  assert.equal(look("r50 j j j r10"), "alive");
});

test("a promised time counts, up to 10 s, and ends when it is taken back", () => {
  assert.equal(look("p4000 r900"), "4000");
  assert.equal(look("p60000 r900"), "10000");
  assert.equal(look("p4000 r100 p0 r500"), "1500");
});

test("another program with the same number starts anew", () => {
  assert.equal(look("r70 o r70"), "alive");
});
