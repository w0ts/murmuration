// The picture that a killed service leaves behind (view/leftover.h): ended, and never any other program.
// Run: pnpm test (or tsx --test mods/analog/test/leftover.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { linuxC } from "../../../host/testing.ts";

const { after, before, test } = linuxC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const TMP = tmpDir("tg-leftover-");
const BIN = join(TMP, "leftover_test");

before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-std=gnu11", "-o", BIN, join(DIR, "leftover_test.c"), "-lpthread"], { stdio: "inherit" });
});
after(() => rmSync(TMP, { recursive: true, force: true }));

test("only the program that the last service started is ended", () => {
  const r = spawnSync(BIN, [], { encoding: "utf8", timeout: 60_000 });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
