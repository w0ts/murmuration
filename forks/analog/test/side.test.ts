// Listening on other channels with one radio chip or both (view/side.h), on made-up chips.
// Run: pnpm test (or tsx --test mods/analog/test/side.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { linuxC } from "../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";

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

for (const [name, what] of Object.entries(TESTS)) {
  test(what, () => {
    const r = spawnSync(join(BIN, name), { encoding: "utf8" });
    assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
  });
}
