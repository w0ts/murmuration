// way_in.h: the More menu names the console only while our home screen is no way in.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("way-in-");
const BIN = join(TMP, "way_in");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-I", resolve(HERE, ".."), "-I", resolve(HERE, "../../../sdk"),
    "-I", resolve(HERE, "../../../runtime/common"), "-o", BIN, resolve(HERE, "way_in_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const menu = (steps: string) => execFileSync(BIN, steps.split(" ")).toString().trim();

test("Home was never asked for, shows a page, is hidden or has closed as it should: no console", () => {
  assert.equal(menu("m a w500 h20 m w9000 m d m w9000 m"), "home home home home home");
});

test("not installed: the console, whatever the record says", () => {
  assert.equal(menu("x m h20 m d m"), "console console console");
});

test("asked for, and nothing came: the console after 3 s, also when an earlier one had closed well", () => {
  assert.equal(menu("a w2999 m w1 m"), "home console");
  assert.equal(menu("a h20 d m a w3000 m"), "home console");
});

test("pressing again and again does not put that off", () => {
  assert.equal(menu("a w1500 a w1500 a m"), "console");
});

test("it came and ended by itself: the console at once, until one lives again or closes well", () => {
  assert.equal(menu("a h20 k m w9000 m a h21 m d m"), "console console home home");
});

test("asking a Home that lives only shows it: the same record afterwards is no failure", () => {
  assert.equal(menu("a h20 a w100 d w9000 m"), "home");
});

test("it lives and cannot open its page: the console, until it can; ended like that, too", () => {
  assert.equal(menu("a h20 b m s m b k m"), "console home console");
});

test("it came and closed well, nobody looked, and the next one does not come: the console 3 s after that was asked for", () => {
  assert.equal(menu("a h20 d a w2999 m w1 m"), "home console");
  assert.equal(menu("a h20 d a w3000 m"), "console");
  assert.equal(menu("a h20 d a w1500 a w1500 m"), "console");
  assert.equal(menu("a h20 d a h21 d w9000 m"), "home");
});

test("a late start counts when it comes", () => {
  assert.equal(menu("a w4000 m h20 m"), "console home");
});
