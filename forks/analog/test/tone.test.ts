// The picture's brightness, contrast and colour: the file, the levels and the filters (tone.h, view/picture.c), and the quick
// bar's way to them and back with the toolkit's host build: keys from $TG_UI_KEYS, what they change saved for the camera.
// Run: pnpm test (or tsx --test mods/analog/test/tone.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { ccSanitized, linuxC } from "../../../host/testing.ts";
import { tmpDir } from "../../../host/leftovers.ts";

const { after, before, test } = linuxC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const MOD = resolve(DIR, "..");
const REPO = resolve(DIR, "../../..");
const CONTRACT = JSON.parse(readFileSync(join(REPO, "contract/device.json"), "utf8"));
const { analog_dir: DATA, log: LOG, run: RUN } = CONTRACT.paths;
const TMP = tmpDir("tg-tone-");

/** Every word that the bar draws, a line each, into $TG_TEST_WORDS */
const WORDS_SRC = `
#include <stdio.h>
#include <stdlib.h>
#include "tg_ui.h"
extern int __real_tg_ui_text(tg_ui *ui, int font, int x, int y, const char *s, uint32_t argb);
int __wrap_tg_ui_text(tg_ui *ui, int font, int x, int y, const char *s, uint32_t argb)
{
    const char *path = getenv("TG_TEST_WORDS");
    FILE *f = path && s ? fopen(path, "a") : NULL;
    if (f) { fprintf(f, "%s\\n", s); fclose(f); }
    return __real_tg_ui_text(ui, font, x, y, s, argb);
}
`;

before(() => {
  execFileSync("cc", [
    "-O2", "-Wall", "-Wextra", "-Wno-unused-function", "-std=gnu11", "-I", join(REPO, "device/lib/ui"), "-I", join(REPO, "device/sdk"),
    "-o", join(TMP, "tone_test"), join(DIR, "tone_test.c"), "-lm",
  ], { stdio: "inherit" });
  writeFileSync(join(TMP, "words.c"), WORDS_SRC);
  const { src } = JSON.parse(readFileSync(join(MOD, "mod.json"), "utf8")).build.bins.quickbar as { src: string[] };
  execFileSync("cc", [
    "-DTG_HOST", "-O1", "-Wall", "-Wextra", "-Wno-unused-parameter", "-Wno-format-truncation", "-std=gnu11",
    "-I", join(REPO, "device/sdk"), "-I", join(REPO, "device/runtime/common"), "-I", join(REPO, "device/lib/ui"),
    "-Wl,--wrap=tg_ui_text", join(TMP, "words.c"),
    "-o", join(TMP, "quickbar"), ...src.map((f) => join(MOD, f)), join(REPO, "device/lib/ui/ui.c"),
    join(REPO, "device/lib/ui/draw.c"), join(REPO, "device/runtime/common/tgc.c"), "-lm", "-lpthread",
  ], { stdio: "inherit" });
});
test("the adjuster's file: not readable, damaged, a full storage, and two writers", () => {
  const root = join(TMP, "save"), bin = join(TMP, "adjust_save_test");
  mkdirSync(root);
  ccSanitized(bin, join(DIR, "adjust_save_test.c"), [
    "-DTG_HOST", "-O1", "-g", "-Wall", "-Wextra", "-Wno-unused-parameter", "-Wno-format-truncation", "-std=gnu11", "-I", join(REPO, "device/sdk"),
    "-I", join(REPO, "device/runtime/common"), "-I", join(REPO, "device/lib/ui"), join(REPO, "device/lib/ui/ui.c"), join(REPO, "device/lib/ui/draw.c"), "-lm", "-lpthread",
  ]);
  const r = spawnSync(bin, [root], { env: { ...process.env, TG_ROOT: root }, encoding: "utf8", timeout: 60000 });
  assert.equal(r.status, 0, `${r.stdout ?? ""}${r.stderr ?? ""}`);
});

after(() => rmSync(TMP, { recursive: true, force: true }));

test("the file, every setting at every level, and the filters before it", () => {
  const r = spawnSync(join(TMP, "tone_test"), { encoding: "utf8", timeout: 60000 });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});

test("the quick bar opens the adjuster, and each camera keeps its own values", () => {
  const root = join(TMP, "root");
  for (const d of [DATA, LOG, join(RUN, "analog"), join(RUN, dirname(CONTRACT.files.popup))]) mkdirSync(join(root, d), { recursive: true });
  const run = (keys: string) => {
    const r = spawnSync(join(TMP, "quickbar"), {
      env: { ...process.env, TG_ROOT: root, TG_RUN_ROOT: join(root, RUN), TG_UI_KEYS: keys, TG_UI_FONTS: join(REPO, "device/lib/ui/font") },
      encoding: "utf8", timeout: 20000,
    });
    assert.equal(r.status, 0, `quickbar failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
    assert.deepEqual(readdirSync(join(root, DATA)), ["picture.conf"]);          /* nothing tuned */
    return readFileSync(join(root, DATA, "picture.conf"), "utf8");
  };
  // the page opens on brightness; Left of it is the camera
  assert.equal(run("LEFT,OK,UP,UP,RIGHT,DOWN,BACK"), "camera=1\n1=2 -1 0\n2=0 0 0\n3=0 0 0\n4=0 0 0\n");
  assert.equal(run("LEFT,OK,LEFT,UP,RIGHT,RIGHT,RIGHT,UP,BACK"), "camera=2\n1=2 -1 0\n2=0 0 1\n3=0 0 0\n4=0 0 0\n");
  assert.equal(run("LEFT,OK,LEFT,DOWN,RIGHT,RIGHT,RIGHT,RIGHT,OK,BACK"), "camera=1\n1=0 0 0\n2=0 0 1\n3=0 0 0\n4=0 0 0\n");
});

test("the quick bar does not write over a file that it cannot read, and keeps a copy of a damaged one", () => {
  const root = join(TMP, "unread"), data = join(root, DATA), conf = join(data, "picture.conf");
  for (const d of [DATA, LOG, join(RUN, "analog"), join(RUN, dirname(CONTRACT.files.popup))]) mkdirSync(join(root, d), { recursive: true });
  const run = () => {
    const r = spawnSync(join(TMP, "quickbar"), {
      env: { ...process.env, TG_ROOT: root, TG_RUN_ROOT: join(root, RUN), TG_UI_KEYS: "LEFT,OK,UP,BACK", TG_UI_FONTS: join(REPO, "device/lib/ui/font") },
      encoding: "utf8", timeout: 20000,
    });
    assert.equal(r.status, 0, `quickbar failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
  };
  const was = "camera=2\n1=4 0 0\n2=1 1 1\n3=0 0 0\n4=0 0 0\n";
  writeFileSync(conf, was);
  chmodSync(conf, 0);
  run();
  chmodSync(conf, 0o644);
  assert.equal(readFileSync(conf, "utf8"), was);
  assert.deepEqual(readdirSync(data), ["picture.conf"]);
  const cut = was.slice(0, 30);
  writeFileSync(conf, cut);
  run();
  assert.equal(readFileSync(conf, "utf8"), "camera=2\n1=4 0 0\n2=2 1 1\n3=0 0 0\n4=0 0 0\n");
  assert.equal(readFileSync(`${conf}.broken`, "utf8"), cut);
});

test("the quick bar says in a word, not by a colour alone, that there is a carrier without a picture", () => {
  const root = join(TMP, "words"), now = join(root, RUN, "analog"), log = join(TMP, "words.txt");
  for (const d of [DATA, LOG, join(RUN, "analog"), join(RUN, dirname(CONTRACT.files.popup))]) mkdirSync(join(root, d), { recursive: true });
  const words = (link: number, video: number) => {
    rmSync(log, { force: true });
    writeFileSync(join(now, "analog.status"), `state=viewing\nlink=${link}\nvideo=${video}\nsync=80\nsignal_db=-60\nstandard=PAL\n`);
    const r = spawnSync(join(TMP, "quickbar"), {
      env: { ...process.env, TG_ROOT: root, TG_RUN_ROOT: join(root, RUN), TG_UI_KEYS: "BACK", TG_UI_FONTS: join(REPO, "device/lib/ui/font"), TG_TEST_WORDS: log },
      encoding: "utf8", timeout: 20000,
    });
    assert.equal(r.status, 0, `quickbar failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
    return readFileSync(log, "utf8").split("\n").filter((w) => /^(SIGNAL|NO VIDEO)/.test(w));
  };
  assert.deepEqual(words(1, 1), ["SIGNAL · PAL"]);
  assert.deepEqual(words(1, 0), ["NO VIDEO"]);
  assert.deepEqual(words(0, 0), ["SIGNAL"]);
});
