// radio_signs.h: what a receiver tells the home screen's strip, and who draws it.
// Run: pnpm test (or tsx --test mods/analog/test/radio_signs.test.ts)
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { ccSanitized, hostC } from "../../../host/testing.ts";

const { after, before, test } = hostC;
const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const BIN = tmpDir("tg-analog-signs-");

before(() => ccSanitized(join(BIN, "signs"), join(DIR, "radio_signs_test.c"), ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-D_GNU_SOURCE"]));
after(() => rmSync(BIN, { recursive: true, force: true }));

test("radio_signs: its text, and one strip at a time", () => {
  const r = spawnSync(join(BIN, "signs"), { encoding: "utf8", cwd: BIN });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
