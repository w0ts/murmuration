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

// a lost one was armed when its link went, unless `aloft` says otherwise
const dji = (linked: number, armed: number, lost: number, pid = 42, aloft = lost) => `boot=${BOOT}\npid=${pid}\nlinked=${linked}\narmed=${armed}\nlost=${lost}\naloft=${aloft}\n`;
const air = (text: string, answered = "", flying = 0, boot = BOOT) => execFileSync(BIN, [text, answered, boot, "42", String(flying)]).toString().trim().split(/\s/)[0];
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

// what only covers DJI's picture: the front camera, a photo, a settings page
// late: well after power-on
const over = (text: string, answered = "", fresh = 1, flying = 0, late = 1, boot = BOOT) => execFileSync(BIN, [text, answered, boot, "42", String(flying), String(fresh), String(late)]).toString();
const lets = (...a: Parameters<typeof over>) => over(...a).includes("lets");
const asks = (...a: Parameters<typeof over>) => over(...a).includes("asks");
const LINK = (linked: number, more = "", pid = 42) => `boot=${BOOT}\npid=${pid}\nlinked=${linked}\narmed=-1\nlost=${linked ? 1 : 0}\naloft=0\n${more}at=5000\n`;

test("no answer of DJI's screen: its last sure word since power-on counts", () => {
  assert.ok(lets(LINK(0)) && lets(LINK(-1)), "surely gone, and then no answer");
  assert.ok(lets(LINK(0, "", 41)) && lets(LINK(0).replace("linked=0\n", ""), "", 0), "an older UI's, or an old one (tg_dji_weigh)");
  const was = LINK(-1, "was=1\n");
  assert.ok(!lets(was) && !lets(was, "", 0), "linked, and then no answer: a question");
  assert.ok(lets(was, `boot=${BOOT}\nlost=1\n`) && !lets(was, `boot=${BOOT}\nlost=2\n`) && !lets(was, `boot=another\nlost=1\n`));
  const old = LINK(1).replace("lost=1\n", "");
  assert.ok(!lets(old, "", 0) && !lets(old.replace("pid=42", "pid=41")), "linked, and an old word since");
  assert.ok(lets(old, `boot=${BOOT}\nlost=0\nunsure=5000\n`, 0) && !lets(old, `boot=${BOOT}\nlost=0\nunsure=4000\n`, 0));
  assert.ok(!lets(old, `boot=${BOOT}\nlost=0\nunsure=5000\n`), "it answers again, linked: never");
  assert.ok(!lets(was.replace("armed=-1", "armed=1"), `boot=${BOOT}\nlost=1\n`) && !lets("", "", 1, 1), "surely armed");
  assert.ok(!lets(was.replace("aloft=0", "aloft=1")) && !lets(LINK(1)));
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

test("lost, and nobody knows whether it was armed: that locks nothing", () => {
  const MINI = `boot=${BOOT}\npid=42\nlinked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nunit=0\nowes=1\ntype=126\naircraft=Mini 4 Pro\nheard=1\n`;
  assert.equal(air(MINI), "none");
  assert.equal(air(MINI.replace("aloft=0\n", "")), "none", "nobody says it");
  assert.equal(air(MINI.replace("aloft=0", "aloft=1")), "maybe", "its motors were on");
  assert.equal(air(MINI.replace("armed=-1", "armed=1")), "armed", "in the first seconds");
  assert.equal(air(MINI.replace("linked=0", "linked=1")), "maybe", "the link is back: DJI's picture is not covered");
  assert.equal(air(MINI.replace("linked=0", "linked=-1")), "maybe");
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

test("Home in a later session of the same power-on: nobody only when that is said in full", () => {
  const again = (text: string, answered = "", flying = 0) => execFileSync(BIN, [text, answered, BOOT, "42", String(flying)]).toString().trim().split("\n")[1];
  const [UNKNOWN, NOBODY, ARMED, THERE] = ["-1", "0", "1", "2"];
  assert.equal(again(dji(0, -1, 0)), NOBODY);
  assert.equal(again(dji(0, -1, 2), `boot=${BOOT}\nlost=2\n`), NOBODY, "lost, and the user has answered for it");
  assert.equal(again(dji(0, -1, 2)), THERE, "lost");
  assert.equal(again(dji(1, 0, 0)), THERE);
  assert.equal(again(dji(1, 1, 0)), ARMED);
  assert.equal(again(dji(0, -1, 0), "", 1), ARMED);
  for (const text of ["", dji(-1, -1, 0), dji(0, -1, -1), "pid=42\nlinked=0\n", dji(0, -1, 0, 41), dji(1, -1, 0, 41)]) assert.equal(again(text), UNKNOWN, text);
});

test("no word at all, well after power-on: a question, once per power-on", () => {
  const off = `boot=${BOOT}\nlost=0\nunsure=0\n`, another = LINK(1).replace(BOOT, "another"), cut = LINK(-1).replace("at=5000\n", "at=50");
  for (const none of ["", another, "?\n", cut]) {
    assert.ok(lets(none, "", 0, 0, 0), "DJI's screen program has only begun");
    assert.ok(!lets(none, "", 0) && !lets(none, off.replace(BOOT, "another"), 0) && !lets(none, off.replace("unsure=0\n", ""), 0));
    assert.ok(lets(none, off, 0), "answered");
    assert.ok(!lets(none, off, 0, 1), "surely armed");
  }
  assert.ok(lets("", "", 0, 0, 1, ""), "without the start's id no answer could count");
  assert.ok(lets(LINK(0).replace("linked=0\n", ""), "", 0), "an old word is one");
  assert.ok(!lets(LINK(1), off) && !lets(LINK(1).replace("lost=1\n", ""), off, 0), "it is no answer to one that was linked");
});

test("Left: Home asks where the link is not known, and only there", () => {
  const was = LINK(-1, "was=1\n"), old = LINK(1).replace("lost=1\n", "");
  for (const text of [was, "", "?\n", LINK(1).replace(BOOT, "another")]) assert.ok(asks(text) && !lets(text), text);
  assert.ok(asks(old, "", 0) && asks(LINK(1, "", 41)), "linked, and an old word since");
  assert.ok(!asks(was, `boot=${BOOT}\nlost=1\n`) && !asks("", `boot=${BOOT}\nlost=0\nunsure=0\n`), "answered: it opens");
  assert.ok(!asks(LINK(1)) && !asks(old) && !asks(LINK(1).replace("armed=-1", "armed=0")), "surely linked");
  assert.ok(!asks(was.replace("armed=-1", "armed=1")) && !asks("", "", 1, 1), "surely armed");
  assert.ok(!asks(was.replace("aloft=0", "aloft=1")) && !asks(LINK(0).replace("lost=0\naloft=0", "lost=1\naloft=1")), "armed when it was lost");
  assert.ok(!asks(LINK(0)) && !asks("", "", 1, 0, 0), "nobody, or the first minute: it opens");
});
