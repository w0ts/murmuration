// Right after a receiver's picture nothing of ours is in front. What was pressed then opened DJI's menu behind our page, and that menu
// had the arrows of every later picture (seen on the goggles 2026-12-28, Right 90 ms after OK on "Scan all").
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";
import { linuxC } from "../../../../host/testing.ts";

const { after, before, test } = linuxC;
const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("gap-");
const BIN = join(TMP, "driver");
before(() => {
  const source = readFileSync(resolve(HERE, "../display.c"), "utf8");
  const begin = source.indexOf("static kf_state g_kf;");
  const end = source.indexOf("\n}\n", source.indexOf("static ssize_t ui_read(int fd, void *buf, size_t count) {"));
  assert.ok(begin > 0 && end > begin, "ui_read is where it was");
  writeFileSync(join(TMP, "ui_read.h"), source.slice(begin, end + 3));
  const sdk = resolve(HERE, "../../../sdk");
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-D_GNU_SOURCE", "-I", sdk, `-DUI_READ="${join(TMP, "ui_read.h")}"`, "-o", BIN, resolve(HERE, "gap_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

// the joystick is built in turned: TG_KEY_*_CODE
const OK = 28, BACK = 158, UP = 108, DOWN = 103, LEFT = 106, RIGHT = 105;
const ARROWS_AND_OK = [UP, DOWN, LEFT, RIGHT, OK];
const run = (lines: string[]): string[] => execFileSync(BIN, { input: lines.join("\n") + "\n" }).toString().split("\n").filter(Boolean);
const press = (code: number) => [`key ${code} 1`, `key ${code} 0`];
const ENDED = ["lease 1", "lease 0"];

test("arrows and OK do not reach DJI's menu for 1.5 s after a picture", () => {
  for (const code of ARROWS_AND_OK) {
    for (const at of [0, 90, 700, 1499]) {
      assert.deepEqual(run([...ENDED, `at ${at}`, ...press(code)]), ["kept", "kept"], `${code} after ${at} ms`);
    }
  }
});

test("then DJI's menu has them again, also when one is still held", () => {
  for (const code of [UP, DOWN, RIGHT, OK]) assert.deepEqual(run([...ENDED, "at 1500", ...press(code)]), ["got", "got"], `${code}`);
  assert.deepEqual(run([...ENDED, "at 1400", `key ${RIGHT} 1`, "at 1600", `key ${RIGHT} 2`, `key ${RIGHT} 0`, ...press(RIGHT)]), ["kept", "kept", "kept", "got", "got"]);
});

test("Back calls Home at every moment, and its hold is let through to the end", () => {
  for (const at of [0, 90, 700, 1499, 1500, 9000]) {
    assert.deepEqual(run([...ENDED, `at ${at}`, `key ${BACK} 1`]), ["kept home"], `after ${at} ms`);
  }
  // DJI's menu is open: Back is DJI's, from the press on to the release after the gap
  const held = [`key ${BACK} 1`, `key ${BACK} 2`, "at 3000", `key ${BACK} 2`, `key ${BACK} 0`];
  assert.deepEqual(run([...ENDED, "menu 1", "at 100", ...held]), ["got", "got", "got", "got"]);
});

test("a press that DJI's menu has gets its release in the gap", () => {
  assert.deepEqual(run(["lease 1", "busy 1", `key ${RIGHT} 1`, "lease 0", "busy 0", "at 100", `key ${RIGHT} 0`]), ["got", "got"]);
});

test("no gap without a picture before it, without Home, and while the next picture runs", () => {
  assert.deepEqual(run(["at 10", ...press(RIGHT)]), ["got", "got"]);
  assert.deepEqual(run(["home 0", ...ENDED, "at 10", ...press(RIGHT)]), ["got", "got"]);
  // the next picture claims Up, Down and Right only; DJI's open menu has all of them
  assert.deepEqual(run([...ENDED, "at 10", "lease 1", ...press(OK), ...press(RIGHT)]), ["got", "got", "kept", "kept"]);
  assert.deepEqual(run([...ENDED, "at 10", "lease 1", "busy 1", ...press(RIGHT)]), ["got", "got"]);
});

// Over DJI's picture only the left panel is ours
test("over DJI's picture Up, Down, Right and OK are always DJI's; Left opens our panel, also turned as the joystick is", () => {
  const OURS = 1, DEAF = 2, CALM = 4;
  for (const code of [UP, DOWN, RIGHT, OK]) {
    assert.deepEqual(run([`edge ${OURS}`, ...press(code)]), ["got", "got"], `${code}`);
    assert.deepEqual(run([`edge ${DEAF}`, ...press(code)]), ["got other", "got"], `${code}: it takes our wish back`);
    assert.deepEqual(run([`edge ${CALM}`, ...press(code)]), ["kept", "kept"], `${code}: right after a warning of DJI's`);
  }
  assert.deepEqual(run([`edge ${OURS}`, ...press(LEFT)]), ["kept panel", "kept"]);
  assert.deepEqual(run([`edge ${DEAF}`, ...press(LEFT)]), ["kept", "kept"]);
  assert.deepEqual(run(["console 1", `edge ${OURS}`, ...press(LEFT)]), ["kept panel", "kept"], "the panel goes before our page");
  assert.deepEqual(run(["console 1", "edge 0", ...press(LEFT)]), ["kept settings", "kept"], "without the panel: our page, as before");
});
