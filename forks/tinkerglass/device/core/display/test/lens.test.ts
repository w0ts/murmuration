// DJI's card with the lenses' values (lens.h): its place above a popup, and how it shows over a hidden GUI.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("lens-");
const BIN = join(TMP, "lens");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-o", BIN, resolve(HERE, "lens_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const drive = (line: string) => execFileSync(BIN, { input: line + "\n" }).toString().trim().split("\n");
/** each step's "state redraw plane-alpha" */
const run = (steps: string) => drive(`run ${steps}`);

test("a view's place: what lies above it, the lens card apart; a view of another group has none", () => {
  assert.deepEqual(drive("find 5 9 1 2 5"), ["2 0 0 0"], "on top");
  assert.deepEqual(drive("find 5 9 1 5 9"), ["1 0 1 0"], "only the lens card above");
  assert.deepEqual(drive("find 5 9 1 5 7 9 8"), ["1 2 1 7"], "the nearest is the one right above");
  assert.deepEqual(drive("find 9 0 1 9 5"), ["1 1 0 5"], "the lens card below a popup");
  assert.deepEqual(drive("find 5 9 1 2 9"), ["-1 0 0 0"]);
  assert.deepEqual(drive("find 0 9 1 2"), ["-1 0 0 0"], "no view");
});

test("a popup is raised once above DJI's views, and not at all for the lens card", () => {
  assert.deepEqual(drive("popup 5 9 1 2 5 9"), ["1 2 5 9 raised 0"]);
  assert.deepEqual(drive("popup 5 9 1 9 5"), ["1 9 5 raised 0"], "the card is raised when it shows, not here");
  assert.deepEqual(drive("popup 5 9 1 5 9 3"), ["1 3 5 9 raised 1"]);
});

test("a view that priority keeps above the popup does not make every frame draw the whole screen", () => {
  assert.deepEqual(drive("popup 5 9 1 5 3 9 90"), ["1 3 5 9 90 raised 1"]);
});

test("over a hidden GUI the plane shows only after a frame with nothing but the card, and hides before the UI draws the rest", () => {
  assert.deepEqual(run("w0 u100 u110 w0 u110 u111 w0 u110 w0 u100 w0 w0 u100"), [
    "off 0 0",
    "off 0 0",
    "draw 1 0",
    "draw 0 0",
    "draw 0 0",
    "ready 0 0",
    "shown 0 255",
    "shown 0 255",
    "shown 0 255",
    "leave 0 255",
    "leave 0 0",
    "hidden 0 0",
    "off 1 0",
  ]);
});

test("a knob turned again while the card goes away brings it back without a full redraw", () => {
  assert.deepEqual(run("w0 u110 u111 w0 u100 u110 w0"), ["off 0 0", "draw 1 0", "ready 0 0", "shown 0 255", "leave 0 255", "shown 0 255", "shown 0 255"]);
  assert.deepEqual(run("w0 u110 u111 w0 u100 w0 w0 u110 w0").slice(-3), ["hidden 0 0", "ready 0 0", "shown 0 255"]);
});

test("a card gone before its frame was out never shows the plane", () => {
  assert.deepEqual(run("w0 u110 u100 w0"), ["off 0 0", "draw 1 0", "off 1 0", "off 0 0"]);
  assert.deepEqual(run("w0 u110 u111 u100 w0"), ["off 0 0", "draw 1 0", "ready 0 0", "off 1 0", "off 0 0"]);
});

test("the app leaves, or shows the GUI itself, while the card is up: the lease's alpha counts and the UI draws everything", () => {
  assert.deepEqual(run("w0 u110 u111 w0 w-1 u010").slice(-2), ["shown 0 -1", "off 1 -1"]);
  assert.deepEqual(run("w0 u110 u111 w0 w255 u010").slice(-2), ["shown 0 255", "off 1 255"]);
  assert.deepEqual(run("w0 u110 u111 w120 u010").slice(-2), ["ready 0 120", "off 1 120"]);
});

test("a shown or half transparent GUI keeps the lease's alpha", () => {
  assert.deepEqual(run("w255 u010 w255 w90 u010 w90"), ["off 0 255", "off 0 255", "off 0 255", "off 0 90", "off 0 90", "off 0 90"]);
});

test("DJI's first values after the start are not shown", () => {
  assert.deepEqual(drive("early -1 90000"), ["1"], "no frame yet");
  assert.deepEqual(drive("early 1000 4999"), ["1"]);
  assert.deepEqual(drive("early 1000 5000"), ["0"]);
});
