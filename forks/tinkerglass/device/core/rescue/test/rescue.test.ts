// The rescue menu on the host: which presses report which choice to tgd (rescue.h), and that it keeps
// reporting. Its pages can be looked at with TG_UI_DUMP. Run: pnpm test
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { linuxC } from "../../../../host/testing.ts";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = linuxC;

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const TMP = tmpDir("tg-rescue-menu-");
const BIN = join(TMP, "menu");
const ROOT = join(TMP, "root"), RUN = join(ROOT, "data/tinkerglass/run");

before(() => {
  mkdirSync(join(RUN, "display"), { recursive: true });
  mkdirSync(join(ROOT, "data/tinkerglass/log"), { recursive: true });
  execFileSync("cc", [
    "-DTG_HOST", "-O1", "-Wall", "-Wextra", "-Werror", "-Wno-unused-parameter", "-Wno-format-truncation", "-std=gnu11",
    "-I", join(REPO, "device/sdk"), "-I", join(REPO, "device/runtime/common"), "-I", join(REPO, "device/lib/ui"),
    "-o", BIN, join(REPO, "device/core/rescue/rescue.c"), join(REPO, "device/lib/ui/ui.c"),
    join(REPO, "device/lib/ui/draw.c"), join(REPO, "device/runtime/common/tgc.c"), "-lm", "-lpthread",
  ], { stdio: "inherit" });
});
after(() => rmSync(TMP, { recursive: true, force: true }));

/** What the menu reports for these presses; the end of the script is Back held. */
function reports(keys: string, args: string[] = [], fonts = join(REPO, "device/lib/ui/font")) {
  const p = spawnSync(BIN, ["--why", "failed", ...args], {
    env: { ...process.env, TG_ROOT: ROOT, TG_RUN_ROOT: RUN, TG_UI_FONTS: fonts, TG_UI_KEYS: keys },
    stdio: ["ignore", "ignore", "ignore", "pipe"], encoding: "utf8", timeout: 20_000,
  });
  return { status: p.status, sent: String(p.output[3]) };
}
const choice = (keys: string, args?: string[]) => reports(keys, args).sent.replaceAll(/[.k]/g, "");
/** Back held; the buttons are still there afterwards. */
const HELD = "EXIT,TIMEOUT";
const PREVIOUS = ["--previous", "v1.0.0-abcdef12"];

test("each row reports its choice, after the first picture", () => {
  assert.equal(choice("OK"), "ra");
  assert.equal(choice("DOWN,OK"), "rd");
});

test("the earlier version: only when there is one, and only after Go back", () => {
  assert.equal(choice("DOWN,DOWN,OK,RIGHT,OK", PREVIOUS), "rv");
  assert.equal(choice(`DOWN,DOWN,OK,OK,${HELD}`, PREVIOUS), "rx", "Cancel comes first");
  assert.equal(choice(`DOWN,DOWN,OK,RIGHT,BACK,${HELD}`, PREVIOUS), "rx");
  assert.equal(choice("DOWN,DOWN,DOWN,OK"), "rd", "none stored: there is no such row");
});

test("modules are stored: a row of its own, before the earlier version", () => {
  const modules = ["--modules", "1"];
  assert.equal(choice("DOWN,OK", modules), "rd");
  assert.equal(choice("DOWN,DOWN,OK", modules), "rb");
  assert.equal(choice("DOWN,DOWN,DOWN,DOWN,OK", modules), "rb", "the last row");
  assert.equal(choice("DOWN,DOWN,OK", [...modules, ...PREVIOUS]), "rb");
  assert.equal(choice("DOWN,DOWN,DOWN,OK,RIGHT,OK", [...modules, ...PREVIOUS]), "rv");
});

test("the joystick is reported as a press; Back is not, as it is still being tapped from power-on", () => {
  assert.match(reports("DOWN,EXIT").sent, /^r\.*k/);
  assert.doesNotMatch(reports("BACK,BACK,EXIT").sent, /k/);
});

test("without buttons it ends, and does not say that Back was held", () => {
  assert.deepEqual(reports("DOWN"), { status: 1, sent: "rk." });
});

test("a version that is only the one before an update has the same choice", () => {
  assert.equal(choice("DOWN,DOWN,OK,RIGHT,OK", ["--earlier", "v1.0.0-abcdef12"]), "rv");
});

test("opened by a Back that is still down: the same rows, and a new hold leaves", () => {
  const held = ["--why", "back", "--held", "1"];
  assert.equal(choice("OK", held), "ra");
  assert.equal(choice("DOWN,OK", held), "rd");
  assert.equal(choice(`TIMEOUT,TIMEOUT,BACK,${HELD}`, held), "rx", "letting go is no choice");
});

test("a choice is made once", () => {
  assert.equal(choice("OK,DOWN,OK"), "ra");
});

test("it keeps reporting while nobody presses anything", () => {
  assert.match(reports("TIMEOUT,TIMEOUT,TIMEOUT,EXIT").sent, /^r\.\.\./);
});

test("without its fonts it ends without saying that it shows", () => {
  assert.deepEqual(reports("OK", [], join(TMP, "none")), { status: 1, sent: "" });
});

test("the word about DJI's recorder: any press closes it", () => {
  const owed = ["--why", "owed"];
  for (const key of ["OK", "DOWN", "LEFT", "BACK"]) assert.equal(choice(key, owed), "rd", key);
  assert.equal(choice(HELD, owed), "rx");
  assert.equal(choice(Array(30).fill("TIMEOUT").join(), owed), "rd", "nobody looks: it must not cover a picture for long");
});

test("the word about a module: any press closes it, and it goes by itself", () => {
  const word = ["--why", "module", "--part", "home", "--reason", "damaged: home.so is missing", "--instead", "0"];
  for (const key of ["OK", "DOWN", "BACK", HELD]) assert.deepEqual([choice(key, word), reports(key, word).status], ["rd", 0], key);
  assert.equal(choice(Array(12).fill("TIMEOUT").join(), word), "rd");
});
