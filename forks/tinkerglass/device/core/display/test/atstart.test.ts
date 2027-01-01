// The home screen comes up by itself once after the start (atstart.h), never over an aircraft's picture or in rescue.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("atstart-");
const BIN = join(TMP, "atstart");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-o", BIN, resolve(HERE, "atstart_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const drive = (line: string) => execFileSync(BIN, { input: line + "\n" }).toString().trim().split("\n");
const session = (ui: number, more = "") => `session mode=start tgd=7 ui=${ui} started=1 healthy=0 dir=x version=0.5.0${more}`;

test("the session's line: this UI's, a rescue's, another UI's or none", () => {
  assert.deepEqual(drive(session(42)), ["1 7"]);
  assert.deepEqual(drive(session(42, " partial=1")), ["0 7"]);
  assert.deepEqual(drive(session(421)), ["-1 7"]);
  assert.deepEqual(drive("session "), ["-1 0"]);
});

test("the aircraft: armed or linked, an older UI's word and 'not known' do not count", () => {
  assert.deepEqual(drive("dji boot=a pid=42 linked=1 armed=-1 lost=0"), ["2", "0"]);
  assert.deepEqual(drive("dji boot=a pid=42 linked=1 armed=1 lost=0"), ["1", "0"]);
  assert.deepEqual(drive("dji boot=a pid=42 linked=0 armed=1 lost=0"), ["1", "0"], "the link broke a moment ago");
  assert.deepEqual(drive("dji boot=a pid=42 linked=0 armed=0 lost=0"), ["0", "0"]);
  assert.deepEqual(drive("dji boot=a pid=42 linked=-1 armed=-1 lost=0"), ["-1", "0"]);
  assert.deepEqual(drive("dji boot=a pid=41 linked=1 armed=1 lost=0"), ["-1", "0"]);
  assert.deepEqual(drive("dji boot=a pid=42 linked=0 armed=-1 lost=1 aloft=1"), ["1", "0"], "armed when it was lost");
  assert.deepEqual(drive("dji boot=a pid=42 linked=0 armed=-1 lost=1 aloft=0"), ["0", "0"], "lost, not known to be armed: Home opens");
  assert.deepEqual(drive("dji boot=a pid=42 linked=0 armed=-1 lost=2 aloft=2 heard=1"), ["1", "0"], "lost, and DJI's radio says that nobody is linked");
  assert.deepEqual(drive("dji "), ["-1", "0"]);
});

test("no aircraft for a second: it opens", () => {
  assert.deepEqual(drive("run 5000:1:-1:0 5200:1:0:0 6100:1:0:0 6200:1:0:0"), ["look", "look", "look", "open"]);
});

test("the UI says 'not linked' first and 'armed' right after: it stays away", () => {
  assert.deepEqual(drive("run 0:1:0:0 600:1:0:0 800:1:1:0"), ["look", "look", "aircraft"]);
});

test("linked: it opens once nobody has said 'armed' for three seconds, counted from the link", () => {
  assert.deepEqual(drive("run 0:1:2:0 2900:1:2:0 3000:1:2:0"), ["look", "look", "open"]);
  assert.deepEqual(drive("run 0:1:0:0 900:1:2:0 3000:1:2:0 3800:1:2:0 3900:1:2:0"), ["look", "look", "look", "look", "open"]);
  assert.deepEqual(drive("run 0:1:2:0 2900:1:1:0"), ["look", "aircraft"]);
  assert.deepEqual(drive("run 0:1:2:0 500:1:2:1"), ["look", "taken"]);
});

test("DJI's radio itself said that nobody is linked: it opens at once, in every other case nothing changes", () => {
  assert.deepEqual(drive("dji boot=a pid=42 linked=0 armed=0 lost=0 heard=1"), ["0", "1"]);
  assert.deepEqual(drive("dji boot=a pid=42 linked=1 armed=-1 lost=0 heard=1"), ["2", "0"]);
  assert.deepEqual(drive("dji boot=a pid=42 linked=0 armed=1 lost=0 heard=1"), ["1", "0"]);
  assert.deepEqual(drive("dji boot=a pid=41 linked=0 armed=0 lost=0 heard=1"), ["-1", "0"], "an older UI's radio");
  assert.deepEqual(drive("run 0:1:0:0 300:1:0:0:1"), ["look", "open"]);
  assert.deepEqual(drive("run 0:1:1:0:1"), ["aircraft"]);
  assert.deepEqual(drive("run 0:1:2:0:1 1000:1:2:0:1"), ["look", "look"], "linked");
  assert.deepEqual(drive("run 0:0:0:0:1"), ["rescue"]);
  assert.deepEqual(drive("run 0:1:0:1:1"), ["taken"]);
  assert.deepEqual(drive("run 0:-1:0:0:1 100:1:-1:0:1 200:1:0:0:1"), ["look", "look", "open"]);
});

test("nobody tells about the aircraft: it opens after three seconds", () => {
  assert.deepEqual(drive("run 0:1:-1:0 2900:1:-1:0 3000:1:-1:0"), ["look", "look", "open"]);
});

test("never in rescue, nor when it is not known what runs, nor over an app", () => {
  assert.deepEqual(drive("run 0:-1:-1:0 100:0:-1:0"), ["look", "rescue"]);
  assert.deepEqual(drive("run 0:-1:0:0 2000:-1:0:0 3000:-1:0:0"), ["look", "look", "no-session"]);
  assert.deepEqual(drive("run 0:1:0:0 500:1:0:1"), ["look", "taken"]);
});

test("a load into a session that runs: tgd has the same number, and it is another session", () => {
  const [first, again] = drive("mark b-1 7 100 5 b-1");
  assert.equal(again, "1", "the same power-on");
  assert.equal(drive("mark b-1 7 100 5 b-1")[0], first, "a UI that crashed or was reloaded: its look is over");
  assert.notEqual(drive("mark b-1 7 100 6 b-1")[0], first, "tgd wrote its note of the modules anew");
  assert.notEqual(drive("mark b-1 8 100 5 b-1")[0], first);
  assert.equal(drive("mark b-1 7 100 5 b-12")[1], "0", "another power-on");
  assert.notEqual("b-1 7", first, "the mark of a version before this one: Home opens once after its update");
});

test("after such a load: it opens without an aircraft, never over one that is linked", () => {
  assert.deepEqual(drive("run 0:1:0:0:0:1 1000:1:0:0:0:1"), ["look", "open"]);
  assert.deepEqual(drive("run 0:1:-1:0:0:1 500:1:2:0:0:1"), ["look", "aircraft"]);
  assert.deepEqual(drive("run 0:1:1:0:0:1"), ["aircraft"]);
  assert.deepEqual(drive("run 0:1:0:1:0:1"), ["taken"], "a receiver has the screen");
});

test("after such a load nobody tells about the aircraft: it stays closed, however long", () => {
  assert.deepEqual(drive("run 0:1:-1:0:0:1 3000:1:-1:0:0:1 9000:1:-1:0:0:1 15000:1:-1:0:0:1"), ["look", "look", "look", "aircraft"]);
  assert.deepEqual(drive("run 0:1:-1:0:0:1 6000:1:0:0:0:1 6900:1:0:0:0:1 7000:1:0:0:0:1"), ["look", "look", "look", "open"], "said late: it opens a second after that");
  assert.deepEqual(drive("run 0:1:0:0:0:1 900:1:-1:0:0:1 3100:1:0:0:0:1 4000:1:0:0:0:1 4100:1:0:0:0:1"), ["look", "look", "look", "look", "open"], "a full second without a break");
  assert.deepEqual(drive("run 0:-1:0:0:0:1 3000:-1:0:0:0:1"), ["look", "no-session"]);
});
