// air.h: may a DJI aircraft be in the air? Only "nobody is there", said in full, lets Left open a whole page over the picture.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("air-");
const BIN = join(TMP, "air");
const BOOT = "11111111-2222-3333-4444-555555555555";
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-fsanitize=address,undefined", "-o", BIN, resolve(HERE, "air_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const dji = (linked: number, armed: number, lost: number, pid = 42) => `boot=${BOOT}\npid=${pid}\nlinked=${linked}\narmed=${armed}\nlost=${lost}\n`;
const air = (text: string, answered = "", flying = 0, boot = BOOT) => execFileSync(BIN, [text, answered, boot, "42", String(flying)]).toString().trim().split(" ")[0];
const flies = (text: string, answered = "", flying = 0) => execFileSync(BIN, [text, answered, BOOT, "42", String(flying)]).toString().includes("flies");

test("nobody is there: only when it is said in full", () => {
  assert.equal(air(dji(0, -1, 0)), "none");
  assert.equal(air(dji(-1, -1, 0)), "maybe", "nobody tells of the link");
  assert.equal(air(dji(0, -1, -1)), "maybe", "nobody tells of a loss");
  assert.equal(air(""), "maybe", "no file");
  assert.equal(air(dji(0, -1, -1), `boot=${BOOT}\nlost=-1\n`), "maybe", "and no answer to it");
  assert.equal(air(`pid=42\nlinked=0\n`), "maybe", "cut before lost=");
  assert.equal(air(dji(0, -1, 0, 41)), "maybe", "an older UI's");
});

test("a linked aircraft may fly, also when it says disarmed", () => {
  assert.equal(air(dji(1, -1, 0)), "maybe");
  assert.equal(air(dji(1, 0, 0)), "maybe");
});

test("armed, by either word", () => {
  assert.equal(air(dji(1, 1, 0)), "armed");
  assert.equal(air(dji(0, -1, 0), "", 1), "armed");
  assert.equal(air("", "", 1), "armed");
});

test("a loss is open until it is answered, in this start and with its number", () => {
  assert.equal(air(dji(0, -1, 2)), "maybe");
  assert.equal(air(dji(0, -1, 2), `boot=${BOOT}\nlost=2\n`), "none");
  assert.equal(air(dji(0, -1, 2), `boot=${BOOT}\nlost=1\n`), "maybe", "the loss before");
  assert.equal(air(dji(0, -1, 2), `boot=${BOOT.replace("1", "9")}\nlost=2\n`), "maybe", "another start");
  assert.equal(air(dji(0, -1, 2), `boot=${BOOT.slice(0, 20)}\nlost=2\n`), "maybe", "cut");
  assert.equal(air(dji(0, -1, 2), "boot=\nlost=2\n", 0, ""), "maybe", "the start's id cannot be read");
  assert.equal(air(dji(1, -1, 2), `boot=${BOOT}\nlost=2\n`), "maybe", "answered, but one is linked");
});

test("a silent page goes at once only where a flight may need its picture", () => {
  assert.ok(flies(dji(1, -1, 0)), "linked");
  assert.ok(flies(dji(1, 1, 0)) && flies("", "", 1), "armed, by either word");
  assert.ok(flies(dji(0, -1, 2)), "lost");
  assert.ok(!flies(dji(0, -1, 2), `boot=${BOOT}\nlost=2\n`), "and the user has answered for it");
  assert.ok(flies(`${dji(-1, -1, 0)}losses=1\n`), "not known, and one was there");
  assert.ok(flies(dji(1, -1, 0, 41)), "DJI's screen was started again beside it");
  assert.ok(!flies(dji(-1, -1, 0)) && !flies(""), "not known, and none was there");
  assert.ok(!flies(dji(0, -1, 0)), "nobody");
  assert.ok(!flies(dji(1, -1, 0).replace(BOOT, "another")), "before the last power-on");
});
