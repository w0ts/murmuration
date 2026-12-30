// Listening on other channels with one radio chip or both (view/side.h), on made-up chips.
// Run: pnpm test (or tsx --test mods/analog/test/side.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { linuxC } from "../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { contractOf } from "./host-contract.ts";

const { after, before, test } = linuxC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const BIN = tmpDir("tg-side-");
const TESTS = {
  side_chip_test: "the hook: chip 0 leaves the picture first, gets nothing that is not allowed, and comes home from everywhere",
  cp_side_test: "the second core: what antennas 0 and 1 hear elsewhere stays out of the picture",
  side_scan_test: "beside the picture: one channel after the other, rests while the picture is weak, ends with Home's word",
  side_direct_test: "with no receiver on: both chips directly, a silent one or a stop leaves them as they were",
};

before(() => {
  for (const name of Object.keys(TESTS)) {
    execFileSync("cc", ["-O2", "-Wall", "-Wextra", "-std=gnu11", "-o", join(BIN, name), join(DIR, `${name}.c`), "-lm"], { stdio: "inherit" });
  }
});
after(() => rmSync(BIN, { recursive: true, force: true }));

test("the second build runs only when it is asked for and whole, in the place of the first", () => {
  const cwd = join(BIN, "switch");
  mkdirSync(join(cwd, "assets"), { recursive: true });
  execFileSync("cc", ["-O2", "-Wall", "-Wextra", "-std=gnu11", "-D_GNU_SOURCE", "-o", join(cwd, "analog_view"), join(DIR, "side_switch_test.c")], { stdio: "inherit" });
  copyFileSync(join(cwd, "analog_view"), join(cwd, "analog_view_side"));
  const r = spawnSync(join(cwd, "analog_view"), { cwd, encoding: "utf8" });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});

/* view/scan.c in both builds of it, with a made-up radio: the switch at 0 is the way of ever, at 1 and 2 the chips are asked first */
test("the search in the second build: scan_direct off never touches a chip", () => {
  const exe = join(BIN, "scan_switch_test");
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Wno-unused-function", "-std=gnu11", "-D_GNU_SOURCE", "-DTG_SIDE_BUILD", "-include", contractOf(BIN, "zv902"),
    "-I", join(DIR, "../../../device/sdk"), "-o", exe, join(DIR, "scan_switch_test.c"), join(DIR, "../view/iqlp.c"), "-lm"], { stdio: "inherit" });
  const r = spawnSync(exe, [join(BIN, "scan-results.txt")], { encoding: "utf8" });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});

for (const [name, what] of Object.entries(TESTS)) {
  test(what, () => {
    const r = spawnSync(join(BIN, name), { encoding: "utf8" });
    assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
  });
}
